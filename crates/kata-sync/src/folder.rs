// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder as sync sees it: a few file operations, so the same sync
//! code runs on the local file system, on a simulated cloud folder in tests,
//! and through the iPhone's folder plugin.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;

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
}

/// The file operations sync needs. Paths are `/`-separated and relative to
/// the sync folder's `Kata` root; every method refuses a path that fails
/// `valid_path` with `InvalidInput`.
pub trait Folder: Send {
    /// The entries in `dir` (`""` for the top level), files and folders
    /// alike. A missing `dir` lists as empty. Hidden entries (names starting
    /// with `.`) are left out.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>>;

    /// Ask the provider to download `path`. Does nothing where every file is
    /// already local.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn request(&self, path: &str) -> io::Result<()>;

    /// The whole file. A file longer than `limit` bytes is refused with
    /// `InvalidData`, so a huge file in the folder can't exhaust memory.
    ///
    /// # Errors
    /// I/O errors, `InvalidData` past `limit`, or `InvalidInput`.
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>>;

    /// Create `path` holding `bytes`, creating its folders as needed. Never
    /// overwrites: an existing file is `AlreadyExists`.
    ///
    /// # Errors
    /// I/O errors, `AlreadyExists`, or `InvalidInput`.
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()>;

    /// Remove `path`. A file already gone is fine.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn remove(&self, path: &str) -> io::Result<()>;
}

/// Whether `path` is safe to use inside the sync folder: one to three parts,
/// each 1 to 255 bytes, none hidden (starting with `.`, which also rules out
/// `.` and `..`), and no control characters, `\` or `:`. Anything that could
/// leave the folder or name a temporary file is refused.
#[must_use]
pub fn valid_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    (1..=3).contains(&parts.len())
        && parts.iter().all(|part| {
            (1..=255).contains(&part.len())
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
/// Dropbox folder, or any other synced folder.
pub struct LocalFolder {
    root: PathBuf,
}

impl LocalFolder {
    /// The folder whose `Kata` root is `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn full(&self, path: &str) -> io::Result<PathBuf> {
        Ok(checked(path)?.split('/').fold(self.root.clone(), |full, part| full.join(part)))
    }

    fn dir(&self, dir: &str) -> io::Result<PathBuf> {
        if dir.is_empty() { Ok(self.root.clone()) } else { self.full(dir) }
    }
}

impl Folder for LocalFolder {
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        let entries = match fs::read_dir(self.dir(dir)?) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut listed = Vec::new();
        for entry in entries {
            let entry = entry?;
            // A name that isn't UTF-8 can't be one of Kata's; skip it.
            let Ok(name) = entry.file_name().into_string() else { continue };
            if name.starts_with('.') {
                continue;
            }
            let meta = entry.metadata()?;
            listed.push(Listed { name, ready: true, len: if meta.is_file() { meta.len() } else { 0 } });
        }
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(listed)
    }

    fn request(&self, path: &str) -> io::Result<()> {
        checked(path).map(|_| ())
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        let file = fs::File::open(self.full(path)?)?;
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
        let dir = target.parent().unwrap_or(&self.root);
        fs::create_dir_all(dir)?;
        let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        let temporary = dir.join(format!(".{name}.tmp-{}", uuid::Uuid::new_v4().simple()));
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()));
        if let Err(e) = written {
            let _ = fs::remove_file(&temporary);
            return Err(e);
        }
        // A hard link appears whole and fails if the name is taken, so a
        // reader never sees a half-written file and nothing is overwritten.
        let linked = fs::hard_link(&temporary, &target);
        let _ = fs::remove_file(&temporary);
        match linked {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(e),
            // No hard links on this file system: still never overwrite, but a
            // reader may see the file while it is written. Sync validates
            // every file, so it skips one that is incomplete.
            Err(_) => OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all())),
        }
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        match fs::remove_file(self.full(path)?) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            done => done,
        }
    }
}
