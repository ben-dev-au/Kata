// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder on Apple systems: every file below the root reached
//! through one open handle on it (decision 38).

use std::collections::HashSet;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags};

use super::path::PathFolder;
use super::{
    Folder, Listed, STALE_TEMPORARY, checked, kept_without_data, no_hard_links, placeholder,
    provider_is_fetching,
};

const DIR: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

/// A sync folder whose files are reached only through a handle on its root.
/// Below the root nothing is opened through a link (`O_NOFOLLOW_ANY`), so a
/// link swapped in after a check can't redirect a read, a write or a
/// removal. The root is opened without following a link in its own place
/// (it may sit below system links such as `/var`), and held for a round:
/// one swapped for another folder mid-round stops the round, and the next
/// round opens the new one.
pub struct AtFolder {
    /// The same root, by path: its plain-name checks, iCloud's download
    /// requests and the folder's place.
    by_path: PathFolder,
    /// Folders already cleared of stale temporary files.
    cleared: Mutex<HashSet<String>>,
    /// How many rounds are open (they nest), and the root they read and
    /// write once opened.
    round: Mutex<Round>,
}

#[derive(Default)]
struct Round {
    depth: usize,
    held: Option<Held>,
}

/// An open root, and the device and file number it had when opened.
struct Held {
    fd: Arc<OwnedFd>,
    id: (u64, u64),
}

fn errno(e: rustix::io::Errno) -> io::Error {
    io::Error::from(e)
}

/// A refused link reads as one: `ELOOP` is what `O_NOFOLLOW(_ANY)` gives.
fn link_refused(e: rustix::io::Errno, path: &str) -> io::Error {
    if e == rustix::io::Errno::LOOP {
        io::Error::new(ErrorKind::InvalidInput, format!("{path} goes through a link"))
    } else {
        errno(e)
    }
}

/// A file's device and file number, as comparable numbers.
fn id_of(stat: &rustix::fs::Stat) -> (u64, u64) {
    (u64::from(stat.st_dev.cast_unsigned()), stat.st_ino)
}

/// `path`'s folder part and its last name.
fn split(path: &str) -> (Option<&str>, &str) {
    match path.rsplit_once('/') {
        Some((dir, name)) => (Some(dir), name),
        None => (None, path),
    }
}

/// Make folder `name` in `dfd` and open it. One already there is fine; a
/// name taken by anything else (a file, a link) is reported as missing.
fn make_and_open(dfd: &OwnedFd, name: &str) -> io::Result<OwnedFd> {
    match rustix::fs::mkdirat(dfd, name, Mode::from_raw_mode(0o777)) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => {}
        Err(e) => return Err(errno(e)),
    }
    rustix::fs::openat(dfd, name, DIR | OFlags::NOFOLLOW, Mode::empty())
        .map_err(|_| io::Error::new(ErrorKind::NotFound, format!("{name} is not a folder")))
}

/// Write a new file `name` in `dfd` whole and durably; one this call made
/// and couldn't finish is removed.
fn write_new_at(dfd: &OwnedFd, name: &str, bytes: &[u8]) -> io::Result<()> {
    let fd = rustix::fs::openat(
        dfd,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
    )
    .map_err(errno)?;
    let mut file = fs::File::from(fd);
    file.write_all(bytes).and_then(|()| file.sync_all()).inspect_err(|_| {
        let _ = rustix::fs::unlinkat(dfd, name, AtFlags::empty());
    })
}

impl AtFolder {
    /// The folder whose `Kata` root is `root`, made when it isn't there but
    /// the folder it is in is.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self::by(PathFolder::new(root))
    }

    /// The folder picked as `root` itself: once gone it is missing, never
    /// empty, and is never made again.
    #[must_use]
    pub fn picked(root: PathBuf) -> Self {
        Self::by(PathFolder::picked(root))
    }

    fn by(by_path: PathFolder) -> Self {
        Self { by_path, cleared: Mutex::new(HashSet::new()), round: Mutex::new(Round::default()) }
    }

    /// The root this round reads and writes: opened at the round's first
    /// call, refused if it is a link, and `NotFound` once its path names
    /// another folder (or none) until the next round begins.
    fn root(&self) -> io::Result<Arc<OwnedFd>> {
        let root = self.by_path.root();
        let now = rustix::fs::lstat(root).map_err(errno)?;
        if FileType::from_raw_mode(now.st_mode) == FileType::Symlink {
            // Refused as a folder that isn't there, as the path folder does,
            // so the person is told the folder is gone.
            return Err(io::Error::new(
                ErrorKind::NotFound,
                format!("{} is a link, not a folder", root.display()),
            ));
        }
        self.by_path.root_is_no_link()?;
        let mut round = self.round.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = round.held.as_ref() {
            return if id_of(&now) == held.id {
                Ok(Arc::clone(&held.fd))
            } else {
                Err(io::Error::new(ErrorKind::NotFound, "the sync folder changed during this round"))
            };
        }
        let fd = rustix::fs::openat(CWD, root, DIR | OFlags::NOFOLLOW, Mode::empty())
            .map_err(|e| link_refused(e, &root.display().to_string()))?;
        let opened = rustix::fs::fstat(&fd).map_err(errno)?;
        if id_of(&opened) != id_of(&now) {
            return Err(io::Error::new(ErrorKind::NotFound, "the sync folder changed as it was opened"));
        }
        let fd = Arc::new(fd);
        // Held only inside a round: a call between rounds keeps nothing.
        if round.depth > 0 {
            round.held = Some(Held { fd: Arc::clone(&fd), id: id_of(&opened) });
        }
        Ok(fd)
    }

    /// The folder `dir` below the root, through no link on the way.
    fn dir_at(root: &OwnedFd, dir: Option<&str>) -> io::Result<Option<OwnedFd>> {
        dir.map(|dir| {
            rustix::fs::openat(root, dir, DIR | OFlags::NOFOLLOW_ANY, Mode::empty())
                .map_err(|e| link_refused(e, dir))
        })
        .transpose()
    }

    /// Remove temporary files a crash left in `dfd`, once per folder.
    fn clear_stale(&self, dfd: &OwnedFd, key: &str) {
        if !self.cleared.lock().unwrap_or_else(PoisonError::into_inner).insert(key.to_owned()) {
            return;
        }
        let Ok(dir) = Dir::read_from(dfd) else { return };
        let now = SystemTime::now();
        for entry in dir.flatten() {
            let Ok(name) = entry.file_name().to_str() else { continue };
            if !(name.starts_with('.') && name.contains(".tmp-")) {
                continue;
            }
            let Ok(stat) = rustix::fs::statat(dfd, name, AtFlags::SYMLINK_NOFOLLOW) else { continue };
            let modified =
                SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(stat.st_mtime).unwrap_or(0));
            if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
                && now.duration_since(modified).is_ok_and(|age| age > STALE_TEMPORARY)
            {
                let _ = rustix::fs::unlinkat(dfd, name, AtFlags::empty());
            }
        }
    }
}

impl AtFolder {
    /// Whether this round has already opened its root.
    fn holds_root(&self) -> bool {
        self.round.lock().unwrap_or_else(PoisonError::into_inner).held.is_some()
    }
}

impl Folder for AtFolder {
    fn round_begins(&self) {
        let mut round = self.round.lock().unwrap_or_else(PoisonError::into_inner);
        round.depth += 1;
        // Only the outermost round takes the folder afresh: one begun
        // inside it reads the folder it already holds.
        if round.depth == 1 {
            round.held = None;
        }
    }

    fn round_ends(&self) {
        let mut round = self.round.lock().unwrap_or_else(PoisonError::into_inner);
        round.depth = round.depth.saturating_sub(1);
        if round.depth == 0 {
            round.held = None;
        }
    }

    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        let dir = if dir.is_empty() { None } else { Some(checked(dir)?) };
        // A folder not made yet lists as empty, but only inside a picked
        // folder still there: one gone fails the round at its first look,
        // and a root that is a link, another folder mid-round, or one this
        // round held and has lost, fails it.
        let root = match self.root() {
            Ok(root) => root,
            Err(e)
                if e.kind() == ErrorKind::NotFound
                    && !self.holds_root()
                    && self.by_path.is_to_be_made()
                    && matches!(rustix::fs::lstat(self.by_path.root()), Err(rustix::io::Errno::NOENT)) =>
            {
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        let dfd = match Self::dir_at(&root, dir) {
            Ok(Some(fd)) => Arc::new(fd),
            Ok(None) => root,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let here = dir.map_or_else(|| self.by_path.root().to_path_buf(), |d| self.by_path.root().join(d));
        let mut listed = Vec::new();
        for entry in Dir::read_from(&*dfd).map_err(errno)? {
            let entry = entry.map_err(errno)?;
            // A name that isn't UTF-8 can't be one of Kata's; skip it.
            let Ok(name) = entry.file_name().to_str() else { continue };
            if let Some(file) = placeholder(name) {
                let downloading = provider_is_fetching(&here.join(file));
                listed.push(Listed { name: file.to_owned(), ready: false, len: 0, downloading });
                continue;
            }
            if name.starts_with('.') {
                continue;
            }
            // Not following links. An entry gone since the listing began is
            // simply not listed.
            let stat = match rustix::fs::statat(&*dfd, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(rustix::io::Errno::NOENT) => continue,
                Err(e) => return Err(errno(e)),
            };
            let name = name.to_owned();
            match FileType::from_raw_mode(stat.st_mode) {
                FileType::RegularFile => {
                    let len = u64::try_from(stat.st_size).unwrap_or(0);
                    if kept_without_data(stat.st_flags) {
                        let downloading = provider_is_fetching(&here.join(&name));
                        listed.push(Listed { name, ready: false, len, downloading });
                    } else {
                        listed.push(Listed { name, ready: true, len, downloading: false });
                    }
                }
                FileType::Directory => listed.push(Listed { name, ready: true, len: 0, downloading: false }),
                _ => {}
            }
        }
        // A file both downloaded and still shown as a placeholder is ready.
        listed.sort_by(|a, b| (&a.name, !a.ready).cmp(&(&b.name, !b.ready)));
        listed.dedup_by(|later, first| later.name == first.name);
        Ok(listed)
    }

    fn request(&self, path: &str) -> io::Result<()> {
        // Asking iCloud for a download goes by path (Foundation has no
        // handle form); it reads and writes nothing of Kata's.
        self.by_path.request(path)
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        let path = checked(path)?;
        let root = self.root()?;
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW_ANY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let fd = rustix::fs::openat(&*root, path, flags, Mode::empty()).map_err(|e| link_refused(e, path))?;
        let file = fs::File::from(fd);
        // Only a plain file, checked on the file as opened.
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(ErrorKind::InvalidInput, format!("{path} is not a file")));
        }
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(io::Error::new(ErrorKind::InvalidData, format!("{path} is over {limit} bytes")));
        }
        Ok(bytes)
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let path = checked(path)?;
        self.by_path.root_is_no_link()?;
        self.by_path.make_root()?;
        let mut dfd = self.root()?;
        let (dir, name) = split(path);
        for part in dir.into_iter().flat_map(|dir| dir.split('/')) {
            dfd = Arc::new(make_and_open(&dfd, part)?);
        }
        self.clear_stale(&dfd, dir.unwrap_or(""));
        let temporary = format!(".{name}.tmp-{}", uuid::Uuid::new_v4().simple());
        write_new_at(&dfd, &temporary, bytes)?;
        // A hard link appears whole and fails if the name is taken, so a
        // reader never sees a half-written file and nothing is overwritten.
        let linked =
            rustix::fs::linkat(&*dfd, temporary.as_str(), &*dfd, name, AtFlags::empty()).map_err(errno);
        let _ = rustix::fs::unlinkat(&*dfd, temporary.as_str(), AtFlags::empty());
        match linked {
            Ok(()) => {}
            Err(e) if no_hard_links(&e) => write_new_at(&dfd, name, bytes)?,
            Err(e) => return Err(e),
        }
        // Make the new name itself durable, not only the file's bytes.
        let _ = rustix::fs::fsync(&*dfd);
        Ok(())
    }

    /// Remove the file and any placeholder standing in for it.
    fn remove(&self, path: &str) -> io::Result<()> {
        let path = checked(path)?;
        let root = self.root()?;
        let (dir, name) = split(path);
        let sub = match Self::dir_at(&root, dir) {
            Ok(sub) => sub,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let dfd: &OwnedFd = sub.as_ref().unwrap_or(&root);
        for file in [name.to_owned(), format!(".{name}.icloud")] {
            match rustix::fs::unlinkat(dfd, file.as_str(), AtFlags::empty()) {
                Ok(()) | Err(rustix::io::Errno::NOENT) => {}
                Err(e) => return Err(errno(e)),
            }
        }
        Ok(())
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        let dir = checked(dir)?;
        let root = self.root()?;
        let (parent, name) = split(dir);
        let sub = match Self::dir_at(&root, parent) {
            Ok(sub) => sub,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let dfd: &OwnedFd = sub.as_ref().unwrap_or(&root);
        // The system refuses a folder with anything in it, so a file another
        // device adds meanwhile is never lost.
        match rustix::fs::unlinkat(dfd, name, AtFlags::REMOVEDIR) {
            Ok(()) | Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTEMPTY) => Ok(()),
            Err(e) => Err(errno(e)),
        }
    }

    fn place(&self) -> String {
        self.by_path.place()
    }
}
