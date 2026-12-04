// SPDX-License-Identifier: AGPL-3.0-or-later
//! The folder interface on the local file system.

use std::io::ErrorKind;

use kata_sync::folder::{Folder, LocalFolder, valid_path};

fn folder() -> (tempfile::TempDir, LocalFolder) {
    let dir = tempfile::tempdir().unwrap();
    let folder = LocalFolder::new(dir.path().to_path_buf());
    (dir, folder)
}

#[test]
fn create_is_whole_or_absent() {
    let (dir, folder) = folder();
    folder.create("log/w/1-1.jsonl", b"hello").unwrap();
    let names: Vec<_> = folder.list("log/w").unwrap().into_iter().map(|l| l.name).collect();
    assert_eq!(names, ["1-1.jsonl"], "no temporary file is left or listed");
    assert_eq!(std::fs::read_dir(dir.path().join("log/w")).unwrap().count(), 1);
    assert_eq!(folder.read("log/w/1-1.jsonl", 100).unwrap(), b"hello");
}

#[test]
fn create_never_overwrites() {
    let (_dir, folder) = folder();
    folder.create("backups/x.jsonl", b"first").unwrap();
    let again = folder.create("backups/x.jsonl", b"second").unwrap_err();
    assert_eq!(again.kind(), ErrorKind::AlreadyExists);
    assert_eq!(folder.read("backups/x.jsonl", 100).unwrap(), b"first");
}

#[test]
fn read_refuses_past_the_limit() {
    let (_dir, folder) = folder();
    folder.create("a", &[0; 10]).unwrap();
    assert_eq!(folder.read("a", 9).unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(folder.read("a", 10).unwrap().len(), 10);
}

#[test]
fn paths_cannot_escape() {
    let long = "x".repeat(300);
    for bad in
        ["", "../x", "/x", "a//b", "log/../../x", "a/./b", "a\0b", ".hidden", "a\\b", "c:x", "a/b/c/d", &long]
    {
        assert!(!valid_path(bad), "{bad:?} should be refused");
    }
    for good in
        ["format.json", "log/0193a4f0-0000-7000-8000-000000000001/1-5.jsonl", "backups/2026-12-05.jsonl"]
    {
        assert!(valid_path(good), "{good:?} should be allowed");
    }
    let (_dir, folder) = folder();
    assert_eq!(folder.create("../escape", b"x").unwrap_err().kind(), ErrorKind::InvalidInput);
    assert_eq!(folder.read("../escape", 10).unwrap_err().kind(), ErrorKind::InvalidInput);
    assert_eq!(folder.remove("/etc/hosts").unwrap_err().kind(), ErrorKind::InvalidInput);
}

#[test]
fn missing_dir_lists_empty_and_missing_file_removes_fine() {
    let (_dir, folder) = folder();
    assert_eq!(folder.list("log").unwrap(), []);
    folder.remove("log/nothing").unwrap();
}

#[test]
fn listing_shows_files_and_folders_ready() {
    let (_dir, folder) = folder();
    folder.create("log/w/1-2.jsonl", b"abc").unwrap();
    let listed = folder.list("log").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "w");
    assert!(listed[0].ready);
    assert_eq!(folder.list("").unwrap().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["log"]);
    let files = folder.list("log/w").unwrap();
    assert_eq!((files[0].len, files[0].ready), (3, true));
    folder.request("log/w/1-2.jsonl").unwrap();
}
