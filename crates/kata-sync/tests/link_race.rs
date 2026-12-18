// SPDX-License-Identifier: AGPL-3.0-or-later
//! A link swapped in for a folder, again and again, while rounds read and
//! write: nothing is ever read from, made in or removed from outside the
//! sync folder (decision 38). About a minute, so the gate runs it:
//! `cargo test -p kata-sync --test link_race -- --ignored`.
#![cfg(any(target_os = "macos", target_os = "ios"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use kata_sync::folder::{Folder, LocalFolder};
use rustix::fs::{CWD, RenameFlags, renameat_with};

const TRIES: usize = 20_000;

/// `picked/Kata/w/secret.txt` says "inside"; `picked/Kata/l` is a link to
/// `outside`, whose `secret.txt` says "OUTSIDE"; `picked/K2` is a link to
/// `outside_root`, a made-up root holding the same.
fn tree(base: &Path) -> PathBuf {
    let root = base.join("picked/Kata");
    fs::create_dir_all(root.join("w")).unwrap();
    fs::write(root.join("w/secret.txt"), "inside").unwrap();
    for outside in ["outside", "outside_root/w"] {
        fs::create_dir_all(base.join(outside)).unwrap();
        fs::write(base.join(outside).join("secret.txt"), "OUTSIDE").unwrap();
    }
    std::os::unix::fs::symlink(base.join("outside"), root.join("l")).unwrap();
    std::os::unix::fs::symlink(base.join("outside_root"), base.join("picked/K2")).unwrap();
    root
}

/// What reached outside: files read from there, and files made or removed
/// there.
fn race(base: &Path, folder: &LocalFolder, a: PathBuf, b: PathBuf) -> (usize, usize, usize) {
    let stop = Arc::new(AtomicBool::new(false));
    let swaps = Arc::new(AtomicUsize::new(0));
    let swapper = {
        let (stop, swaps) = (Arc::clone(&stop), Arc::clone(&swaps));
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if renameat_with(CWD, &a, CWD, &b, RenameFlags::EXCHANGE).is_ok() {
                    swaps.fetch_add(1, Ordering::Relaxed);
                }
            }
        })
    };
    let mut read_outside = 0;
    for i in 0..TRIES {
        if i % 100 == 0 {
            folder.round_ends();
            folder.round_begins();
        }
        if folder.read("w/secret.txt", 100).is_ok_and(|bytes| bytes == b"OUTSIDE") {
            read_outside += 1;
        }
        let _ = folder.create(&format!("w/new-{i}"), b"x");
        let _ = folder.remove("w/secret.txt");
    }
    stop.store(true, Ordering::Relaxed);
    swapper.join().unwrap();
    let swap_count = swaps.load(Ordering::Relaxed);
    assert!(swap_count > 1_000, "the swap barely ran: {swap_count}");
    let made = ["outside", "outside_root/w"]
        .iter()
        .map(|d| {
            fs::read_dir(base.join(d)).unwrap().flatten().filter(|e| e.file_name() != "secret.txt").count()
        })
        .sum();
    let removed =
        ["outside", "outside_root/w"].iter().filter(|d| !base.join(d).join("secret.txt").exists()).count();
    // The counts the ledger records (seen with `--nocapture`).
    eprintln!(
        "{TRIES} tries, {swap_count} swaps: read {read_outside}, made {made}, removed {removed} outside"
    );
    (read_outside, made, removed)
}

#[test]
#[ignore = "about a minute; run at the gate"]
fn no_raced_link_ever_escapes() {
    let sub = tempfile::tempdir().unwrap();
    let root = tree(sub.path());
    let folder = LocalFolder::new(root.clone());
    let escaped = race(sub.path(), &folder, root.join("w"), root.join("l"));
    assert_eq!(escaped, (0, 0, 0), "a subfolder swapped: (read, made, removed) outside");

    let top = tempfile::tempdir().unwrap();
    let root = tree(top.path());
    let folder = LocalFolder::new(root.clone());
    let escaped = race(top.path(), &folder, root.clone(), top.path().join("picked/K2"));
    assert_eq!(escaped, (0, 0, 0), "the root swapped: (read, made, removed) outside");
}
