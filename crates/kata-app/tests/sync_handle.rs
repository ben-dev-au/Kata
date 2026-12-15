// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's handle on sync: a pause held while the library is rewound.

use std::path::Path;

use kata_app::state::LIBRARY_FILE;
use kata_app::sync::app::SyncHandle;
use kata_app::sync::folder_choice::{FolderChoice, SyncSettings};
use kata_core::clock::SystemClock;
use kata_core::store::Library;

fn files_in(dir: &Path) -> usize {
    walk(dir)
}

fn walk(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .map(|e| e.unwrap().path())
            .map(|p| if p.is_dir() { walk(&p) } else { 1 })
            .sum()
    })
}

#[test]
fn a_held_pause_runs_no_round_until_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let mut study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(shared.path().to_path_buf()));
    settings.save(dir.path()).unwrap();
    let sync = SyncHandle::default();
    sync.opened(dir.path(), study.device());
    sync.settle();
    let root = shared.path().join("Kata");
    let before = files_in(&root);
    assert!(before > 0, "the first round wrote the folder");
    let held = sync.pause().expect("a service runs");
    study.create_deck("Made while paused", None).unwrap();
    sync.now();
    sync.settle();
    assert_eq!(files_in(&root), before, "no round while held");
    drop(held);
    sync.now();
    sync.settle();
    assert!(files_in(&root) > before, "the round runs once let go");
    sync.stop();
}
