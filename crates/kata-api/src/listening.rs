// SPDX-License-Identifier: AGPL-3.0-or-later
//! The port an open Kata really listens on, and its server's mark, kept
//! in its folder while it does. The `kata` command and the MCP server send
//! the key only there, once the server there proves it knows the mark
//! (`prove`): a port Connections names may be held by another program
//! (Anki, when Kata found it in use), and so may one Kata left without
//! clearing this record, and neither must ever hear the key.

use std::fs;
use std::io;
use std::path::Path;

/// The file's name in Kata's folder.
pub const LISTENING_FILE: &str = "listening";

/// Keeps `port` as the one Kata listens on, with its server's `mark`, or
/// with `None` says it listens on none.
///
/// # Errors
/// When the folder can't be written.
pub fn record(folder: &Path, listening: Option<(u16, &str)>) -> io::Result<()> {
    let path = folder.join(LISTENING_FILE);
    let Some((port, mark)) = listening else {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    };
    // Written beside it, then moved over it: a reader never sees half.
    let next = folder.join(format!("{LISTENING_FILE}.next"));
    fs::write(&next, format!("{port} {mark}"))?;
    fs::rename(&next, &path)
}

/// The port Kata keeps as listening on, if any.
#[must_use]
pub fn port(folder: &Path) -> Option<u16> {
    read(folder).map(|(port, _)| port)
}

/// The port Kata keeps as listening on, and its server's mark, if any.
#[must_use]
pub fn read(folder: &Path) -> Option<(u16, String)> {
    let text = fs::read_to_string(folder.join(LISTENING_FILE)).ok()?;
    let (port, mark) = text.trim().split_once(' ')?;
    let port = port.parse().ok().filter(|&p| p != 0)?;
    (!mark.is_empty()).then(|| (port, mark.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_kept_is_read_back_until_cleared() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(port(dir.path()), None);
        record(dir.path(), Some((8766, "m1"))).unwrap();
        assert_eq!(read(dir.path()), Some((8766, "m1".into())));
        assert_eq!(port(dir.path()), Some(8766));
        record(dir.path(), None).unwrap();
        assert_eq!(port(dir.path()), None);
        record(dir.path(), None).unwrap();
        fs::write(dir.path().join(LISTENING_FILE), "not a port").unwrap();
        assert_eq!(port(dir.path()), None);
        // A port with no mark can't be proved, so it isn't Kata's.
        fs::write(dir.path().join(LISTENING_FILE), "8766").unwrap();
        assert_eq!(port(dir.path()), None);
    }
}
