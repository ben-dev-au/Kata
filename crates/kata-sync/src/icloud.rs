// SPDX-License-Identifier: AGPL-3.0-or-later
//! iCloud Drive on a Mac or iPhone: whether a file not downloaded is being fetched
//! now, and asking for one to be. Every failure is an `io::Error` or a
//! plain "no", never a panic. No unsafe code: each resource key is made
//! from its documented value rather than read from Foundation's statics.
//! Each call runs in its own release pool, since sync's thread lives long
//! and has none to drain what Foundation hands back for later release.

use std::io;
use std::path::Path;

use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSArray, NSFileManager, NSNumber, NSString, NSURL};

/// The value of Foundation's `NSURLUbiquitousItemIsDownloadingKey`.
const IS_DOWNLOADING: &str = "NSURLUbiquitousItemIsDownloadingKey";

fn file_url(path: &Path) -> io::Result<Retained<NSURL>> {
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a path that isn't UTF-8"))?;
    Ok(NSURL::fileURLWithPath(&NSString::from_str(path)))
}

/// Whether iCloud says it is fetching the file at `path` now. No for a file
/// not in iCloud, or when it can't say.
pub(crate) fn downloading(path: &Path) -> bool {
    autoreleasepool(|_| is_downloading(path))
}

fn is_downloading(path: &Path) -> bool {
    let Ok(url) = file_url(path) else { return false };
    let key = NSString::from_str(IS_DOWNLOADING);
    let keys = NSArray::from_retained_slice(std::slice::from_ref(&key));
    let Ok(values) = url.resourceValuesForKeys_error(&keys) else { return false };
    values
        .objectForKey(&key)
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .is_some_and(|n| n.boolValue())
}

/// Ask iCloud to download the file at `path`. Nothing for a file not in
/// iCloud.
///
/// # Errors
/// iCloud's refusal, as `Other`, or `InvalidInput` for a path that isn't
/// UTF-8.
pub(crate) fn request(path: &Path) -> io::Result<()> {
    autoreleasepool(|_| start_download(path))
}

fn start_download(path: &Path) -> io::Result<()> {
    let url = file_url(path)?;
    let manager = NSFileManager::defaultManager();
    if !manager.isUbiquitousItemAtURL(&url) {
        return Ok(());
    }
    manager
        .startDownloadingUbiquitousItemAtURL_error(&url)
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))
}
