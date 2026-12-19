// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder reached by checked paths.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use super::{
    Folder, Listed, STALE_TEMPORARY, checked, make_dir, no_hard_links, placeholder, provider_is_fetching,
    readable_now,
};

/// A sync folder reached by checked paths, for systems without Apple's
/// `O_NOFOLLOW_ANY` (decision 38's weakness remains there: a link swapped
/// in between a check and its use is followed). On a local file system: the Mac's iCloud Drive folder, a
/// Dropbox folder, or any other synced folder. Links inside it are never
/// followed (nor is a root that is one), and only plain files and folders
/// are listed or read, so nothing outside it is reached and nothing can
/// make a read wait.
pub struct PathFolder {
    root: PathBuf,
    /// The root is the folder picked itself, so it is never made here.
    picked: bool,
    /// Folders already cleared of stale temporary files.
    cleared: Mutex<HashSet<PathBuf>>,
    /// The root as the system names it, once it could be resolved.
    place: OnceLock<String>,
}

impl PathFolder {
    /// The folder whose `Kata` root is `root`, made when it isn't there but
    /// the folder it is in is.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self::at(root, false)
    }

    /// The folder picked as `root` itself: once gone it is missing, never
    /// empty, and is never made again.
    #[must_use]
    pub fn picked(root: PathBuf) -> Self {
        Self::at(root, true)
    }

    fn at(root: PathBuf, picked: bool) -> Self {
        // Drop a trailing slash and any `.`: the system follows a link
        // spelled with either before looking at it, which would hide a
        // root that is a link from the check below. Paths compare by their
        // parts, so the spellings are compared as written.
        let plain: PathBuf = root.components().collect();
        let root = if plain.as_os_str() == root.as_os_str() { root } else { plain };
        Self { root, picked, cleared: Mutex::new(HashSet::new()), place: OnceLock::new() }
    }

    /// The root, as given (made plain).
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// `path` under the root, refusing a path through a link.
    fn full(&self, path: &str) -> io::Result<PathBuf> {
        self.root_is_no_link()?;
        let mut full = self.root.clone();
        for part in checked(path)?.split('/') {
            full.push(part);
            if fs::symlink_metadata(&full).is_ok_and(|meta| meta.file_type().is_symlink()) {
                return Err(io::Error::new(ErrorKind::InvalidInput, format!("{path} goes through a link")));
            }
        }
        Ok(full)
    }

    /// Whether a root that isn't there is only one not made yet: it goes
    /// inside the folder picked, which is there.
    pub(crate) fn is_to_be_made(&self) -> bool {
        !self.picked && self.root.parent().is_some_and(Path::is_dir)
    }

    /// Make the root if it isn't there, only inside a picked folder still
    /// there (one gone, a drive not mounted, must not become a copy on this
    /// disk). A root picked itself is left to be found missing.
    pub(crate) fn make_root(&self) -> io::Result<()> {
        if self.picked { Ok(()) } else { make_dir(&self.root) }
    }

    /// Refuse a root that is itself a link: following it would reach
    /// outside the picked folder. The folder the root is in may be one. A
    /// root through `..` is refused too, as it may climb out of a link.
    pub(crate) fn root_is_no_link(&self) -> io::Result<()> {
        if !matches!(self.root.components().next_back(), Some(Component::Normal(_)))
            || self.root.components().any(|part| part == Component::ParentDir)
        {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                format!("{} doesn't name a folder plainly", self.root.display()),
            ));
        }
        match fs::symlink_metadata(&self.root) {
            Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
                ErrorKind::NotFound,
                format!("{} is a link, not a folder", self.root.display()),
            )),
            _ => Ok(()),
        }
    }

    fn dir(&self, dir: &str) -> io::Result<PathBuf> {
        self.root_is_no_link()?;
        if dir.is_empty() { Ok(self.root.clone()) } else { self.full(dir) }
    }

    /// Remove temporary files a crash left in `dir`, once per folder.
    fn clear_stale(&self, dir: &Path) {
        let Ok(mut cleared) = self.cleared.lock() else { return };
        if !cleared.insert(dir.to_path_buf()) {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else { return };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let stale = entry.metadata().ok().filter(fs::Metadata::is_file).and_then(|m| m.modified().ok());
            if name.starts_with('.')
                && name.contains(".tmp-")
                && stale.is_some_and(|at| now.duration_since(at).is_ok_and(|age| age > STALE_TEMPORARY))
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Write a new file whole and durably. If writing fails after the file is
/// created, remove it; a file this call didn't create is never touched.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes).and_then(|()| file.sync_all()).inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

/// Open a file to read without following a link in its own place, and
/// without waiting on a pipe for a writer. `full` has just refused a link
/// anywhere under the root; this refuses one swapped in for the file since.
/// (A folder swapped for a link in that moment isn't refused: refusing
/// links all the way up would refuse the links many systems have above the
/// root, such as `/var` on macOS.)
#[cfg(unix)]
fn open_plain(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
}

/// Open a file to read, refusing anything but a plain file. Elsewhere the
/// check comes just before opening; links there need special rights.
#[cfg(not(unix))]
fn open_plain(path: &Path) -> io::Result<fs::File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "not a file"));
    }
    fs::File::open(path)
}

impl Folder for PathFolder {
    /// Each call checks its path afresh, so a round needs no setting up.
    fn round_begins(&self) {}

    fn round_ends(&self) {}

    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        let here = self.dir(dir)?;
        let entries = match fs::read_dir(&here) {
            Ok(entries) => entries,
            // A folder not made yet lists as empty, but only inside a picked
            // folder still there: one gone fails the round at its first look.
            Err(e) if e.kind() == ErrorKind::NotFound && (self.is_to_be_made() || self.root.is_dir()) => {
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        let mut listed = Vec::new();
        for entry in entries {
            let entry = entry?;
            // A name that isn't UTF-8 can't be one of Kata's; skip it.
            let Ok(name) = entry.file_name().into_string() else { continue };
            if let Some(file) = placeholder(&name) {
                // An iCloud file not downloaded: listed under its own name,
                // not ready, so it is waited on rather than taken for gone.
                let downloading = provider_is_fetching(&here.join(file));
                listed.push(Listed { name: file.to_owned(), ready: false, len: 0, downloading });
                continue;
            }
            if name.starts_with('.') {
                continue;
            }
            // Not following links. An entry gone since the listing began
            // (another device removed it) is simply not listed.
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if meta.is_file() {
                // A file kept without its data is like a placeholder: reading
                // it would wait for the whole download, so it is asked for and
                // waited on instead. Its size is the real one.
                if !readable_now(&meta) {
                    let downloading = provider_is_fetching(&here.join(&name));
                    listed.push(Listed { name, ready: false, len: meta.len(), downloading });
                    continue;
                }
                listed.push(Listed { name, ready: true, len: meta.len(), downloading: false });
            } else if meta.is_dir() {
                listed.push(Listed { name, ready: true, len: 0, downloading: false });
            }
        }
        // A file both downloaded and still shown as a placeholder is ready.
        listed.sort_by(|a, b| (&a.name, !a.ready).cmp(&(&b.name, !b.ready)));
        listed.dedup_by(|later, first| later.name == first.name);
        Ok(listed)
    }

    fn request(&self, path: &str) -> io::Result<()> {
        let full = self.full(path)?;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        crate::icloud::request(&full)?;
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let _ = full;
        Ok(())
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        let file = open_plain(&self.full(path)?)?;
        // Only a plain file, checked on the file as opened.
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(ErrorKind::InvalidInput, format!("{path} is not a file")));
        }
        let mut bytes = Vec::new();
        // Read one byte past the limit, so a file that grew since it was
        // listed is still caught.
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(io::Error::new(ErrorKind::InvalidData, format!("{path} is over {limit} bytes")));
        }
        Ok(bytes)
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let target = self.full(path)?;
        let dir = target.parent().unwrap_or(&self.root).to_path_buf();
        // The root, then each folder below it in turn, so none above the
        // root is ever made.
        self.make_root()?;
        let mut made = self.root.clone();
        for part in dir.strip_prefix(&self.root).map_err(io::Error::other)?.components() {
            made.push(part);
            make_dir(&made)?;
        }
        // Check again: a link could have taken a folder's place meanwhile.
        let target = self.full(path)?;
        self.clear_stale(&dir);
        let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        let temporary = dir.join(format!(".{name}.tmp-{}", uuid::Uuid::new_v4().simple()));
        write_new(&temporary, bytes)?;
        // A hard link appears whole and fails if the name is taken, so a
        // reader never sees a half-written file and nothing is overwritten.
        let linked = fs::hard_link(&temporary, &target);
        let _ = fs::remove_file(&temporary);
        match linked {
            Ok(()) => {}
            // No hard links on this file system: still never overwrite, but
            // a reader may see the file while it is written. Sync checks
            // every file's length against its name, so it skips one that is
            // incomplete; one that fails part-way is removed.
            Err(e) if no_hard_links(&e) => write_new(&target, bytes)?,
            Err(e) => return Err(e),
        }
        // Make the new name itself durable, not only the file's bytes.
        if let Ok(dir) = fs::File::open(&dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    /// Remove the file and any placeholder standing in for it, so a file
    /// not downloaded here is removed too.
    fn remove(&self, path: &str) -> io::Result<()> {
        let full = self.full(path)?;
        let name = full.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let stand_in = full.with_file_name(format!(".{name}.icloud"));
        for file in [&full, &stand_in] {
            match fs::remove_file(file) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    /// The root with links, `.` and `..` resolved and no trailing slash, so
    /// one folder named two ways is one place; as given, if it can't be
    /// resolved yet.
    fn place(&self) -> String {
        if let Some(place) = self.place.get() {
            return place.clone();
        }
        match fs::canonicalize(&self.root) {
            Ok(resolved) => self.place.get_or_init(|| resolved.to_string_lossy().into_owned()).clone(),
            Err(_) => self.root.to_string_lossy().into_owned(),
        }
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        // The system refuses a folder with anything in it, so a file another
        // device adds meanwhile is never lost.
        match fs::remove_dir(self.full(dir)?) {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Ok(()),
            done => done,
        }
    }
}
