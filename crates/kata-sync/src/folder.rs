// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder as sync sees it: a few file operations, so the same sync
//! code runs on the local file system, on a simulated cloud folder in tests,
//! and through the iPhone's folder plugin.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// How old a temporary file must be before it counts as left by a crash.
/// Younger ones may be another device's, still being written.
const STALE_TEMPORARY: Duration = Duration::from_hours(24);

/// One entry in a folder listing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Listed {
    /// The entry's name (not its path).
    pub name: String,
    /// Whether it can be read now. A cloud provider can list a file before
    /// it has downloaded it; ask for it with `Folder::request`.
    pub ready: bool,
    /// Its size in bytes, as listed (0 for a folder).
    pub len: u64,
    /// Whether the provider says it is fetching the file now, so waiting
    /// for it costs no patience. Only a file not ready can be.
    pub downloading: bool,
}

/// The file operations sync needs. Paths are `/`-separated and relative to
/// the sync folder's `Kata` root; every method refuses a path that fails
/// `valid_path` with `InvalidInput`.
pub trait Folder: Send {
    /// The entries in `dir` (`""` for the top level), files and folders
    /// alike. A missing `dir` lists as empty. Hidden entries (names starting
    /// with `.`) are left out, but a provider's placeholder for a file not
    /// downloaded is listed under the file's name, not ready. So is a file
    /// the system keeps without its data, with its real size.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>>;

    /// Ask the provider to download `path`, where it can: `LocalFolder` asks
    /// iCloud Drive on a Mac. Does nothing where every file is already
    /// local, or where only the provider or the person can start a download.
    ///
    /// # Errors
    /// I/O errors, the provider's refusal, or `InvalidInput` for a path
    /// `valid_path` refuses or one through a link.
    fn request(&self, path: &str) -> io::Result<()>;

    /// The whole file. A file longer than `limit` bytes is refused with
    /// `InvalidData`, so a huge file in the folder can't exhaust memory.
    ///
    /// # Errors
    /// I/O errors, `InvalidData` past `limit`, or `InvalidInput`.
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>>;

    /// Create `path` holding `bytes`, creating its folders as needed, but
    /// never the folder the root is in. Never overwrites: an existing file
    /// is `AlreadyExists`.
    ///
    /// # Errors
    /// I/O errors, `AlreadyExists`, or `InvalidInput`.
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()>;

    /// Remove `path`. A file already gone is fine.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn remove(&self, path: &str) -> io::Result<()>;

    /// Remove the folder `dir` if it is empty. One gone, or holding
    /// anything, is fine and left as it is.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn remove_dir(&self, dir: &str) -> io::Result<()>;

    /// Where the folder is, the same from session to session, so what sync
    /// keeps about one folder is never taken for another's.
    fn place(&self) -> String;
}

/// Whether `path` is safe to use inside the sync folder: one to three parts,
/// each 1 to 200 bytes (leaving room for a temporary name within the usual
/// 255), none hidden (starting with `.`, which also rules out `.` and `..`),
/// and no control characters, `\` or `:`. Anything that could leave the
/// folder or name a temporary file is refused.
#[must_use]
pub fn valid_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    (1..=3).contains(&parts.len())
        && parts.iter().all(|part| {
            (1..=200).contains(&part.len())
                && !part.starts_with('.')
                && !part.chars().any(|c| c.is_control() || c == '\\' || c == ':')
        })
}

fn checked(path: &str) -> io::Result<&str> {
    if valid_path(path) {
        Ok(path)
    } else {
        Err(io::Error::new(ErrorKind::InvalidInput, format!("not a sync folder path: {path:?}")))
    }
}

/// A sync folder on the local file system: the Mac's iCloud Drive folder, a
/// Dropbox folder, or any other synced folder. Links inside it are never
/// followed (nor is a root that is one), and only plain files and folders
/// are listed or read, so nothing outside it is reached and nothing can
/// make a read wait.
pub struct LocalFolder {
    root: PathBuf,
    /// Folders already cleared of stale temporary files.
    cleared: Mutex<HashSet<PathBuf>>,
    /// The root as the system names it, once it could be resolved.
    place: OnceLock<String>,
}

impl LocalFolder {
    /// The folder whose `Kata` root is `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        // Drop a trailing slash and any `.`: the system follows a link
        // spelled with either before looking at it, which would hide a
        // root that is a link from the check below. Paths compare by their
        // parts, so the spellings are compared as written.
        let plain: PathBuf = root.components().collect();
        let root = if plain.as_os_str() == root.as_os_str() { root } else { plain };
        Self { root, cleared: Mutex::new(HashSet::new()), place: OnceLock::new() }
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

    /// Whether the folder the root is in is there.
    fn picked_is_there(&self) -> bool {
        self.root.parent().is_some_and(Path::is_dir)
    }

    /// Refuse a root that is itself a link: following it would reach
    /// outside the picked folder. The folder the root is in may be one. A
    /// root through `..` is refused too, as it may climb out of a link.
    fn root_is_no_link(&self) -> io::Result<()> {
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

/// Whether a failed hard link means the file system has none, rather than
/// a real failure (no space, no folder, an I/O error).
fn no_hard_links(e: &io::Error) -> bool {
    // EPERM: what Linux file systems without hard links return.
    const EPERM: i32 = 1;
    e.kind() == ErrorKind::Unsupported || (cfg!(unix) && e.raw_os_error() == Some(EPERM))
}

/// Make the folder `dir`, whose parent is there. One already there is
/// fine; a name taken by anything else (a file, a link to nowhere) is
/// reported as missing.
fn make_dir(dir: &Path) -> io::Result<()> {
    match fs::create_dir(dir) {
        Ok(()) => Ok(()),
        Err(_) if dir.is_dir() => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            Err(io::Error::new(ErrorKind::NotFound, format!("{} is not a folder", dir.display())))
        }
        Err(e) => Err(e),
    }
}

/// The file an iCloud placeholder (`.name.icloud`) stands in for.
fn placeholder(name: &str) -> Option<&str> {
    let file = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    (!file.is_empty() && !file.starts_with('.')).then_some(file)
}

/// The Mac's mark (`SF_DATALESS` in `sys/stat.h`) on a file kept without its
/// data: an iCloud file not downloaded, where no placeholder is made.
#[cfg(any(target_os = "macos", target_os = "ios"))]
const SF_DATALESS: u32 = 0x4000_0000;

/// Whether a file's flags say the file system keeps it without its data.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn kept_without_data(flags: u32) -> bool {
    flags & SF_DATALESS != 0
}

/// Whether the file `meta` describes can be read now, without waiting for a
/// download. Only Apple's systems keep files without their data;
/// elsewhere, yes.
fn readable_now(meta: &fs::Metadata) -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        #[cfg(target_os = "ios")]
        use std::os::ios::fs::MetadataExt;
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::MetadataExt;
        !kept_without_data(meta.st_flags())
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        let _ = meta;
        true
    }
}

/// Whether the provider says it is fetching the file at `path` now. Only
/// iCloud Drive on a Mac or iPhone can say; elsewhere, no.
fn provider_is_fetching(path: &Path) -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    return crate::icloud::downloading(path);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        let _ = path;
        false
    }
}

impl Folder for LocalFolder {
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        let here = self.dir(dir)?;
        let entries = match fs::read_dir(&here) {
            Ok(entries) => entries,
            // A folder not made yet lists as empty, but only inside a picked
            // folder still there: one gone fails the round at its first look.
            Err(e) if e.kind() == ErrorKind::NotFound && self.picked_is_there() => return Ok(Vec::new()),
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
        // Make the root only inside a picked folder still there (one gone, a
        // drive not mounted, must not become a copy on this disk), then each
        // folder below it in turn, so none above the root is ever made.
        make_dir(&self.root)?;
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::kept_without_data;

    /// The flags from the Mac's `sys/stat.h` that sit beside the dataless
    /// mark and must not be taken for it.
    const OTHER_FLAGS: [u32; 7] = [0x20, 0x8000, 0x1_0000, 0x2_0000, 0x8_0000, 0x80_0000, 0x8000_0000];

    #[test]
    fn only_the_dataless_mark_means_a_file_is_kept_without_its_data() {
        assert!(kept_without_data(0x4000_0000));
        assert!(!kept_without_data(0));
        for flag in OTHER_FLAGS {
            assert!(!kept_without_data(flag), "flag {flag:#x} taken for dataless");
            assert!(kept_without_data(flag | 0x4000_0000), "flag {flag:#x} hid the mark");
        }
    }
}
