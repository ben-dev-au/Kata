// SPDX-License-Identifier: AGPL-3.0-or-later
//! Quitting while writes still wait (decision 99). Asked to quit, the app
//! writes what is queued; if a write fails (a busy or full disk), the quit
//! is held and the page asks: try again, or quit anyway, which keeps what
//! is left in a file to be written the next time Kata opens.
//!
//! Where the quit can't be held (the system ending the app), what is left
//! is kept in that file all the same.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kata_api::lock::Waited;

use crate::commands::CommandError;
use crate::data_folder::{DataFolder, NotHeld};
use crate::state::{OpenFailed, OpenFailure, Shared};
use crate::unsaved::{self, Batch, Notice, Replayed, Waiting};
use crate::writes::{Unsaved, message};

/// The longest Kata waits, before opening the library, for a `kata`
/// command or an assistant working on it directly to finish. Their
/// requests take moments; one still at work after this is stopped or
/// stuck, or a long import, and Kata opens anyway and says so.
pub(crate) const COMMANDS_TIME: Duration = Duration::from_secs(15);

/// What asking to quit came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitStep {
    /// Everything is written (or kept): the app may go.
    Go,
    /// Writes are left: the quit is held until the page answers.
    Held(Unsaved),
    /// Already being answered: nothing more to do.
    Busy,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Running,
    /// Writing what is queued, before going or holding.
    Finishing,
    Held(Unsaved),
    Going,
}

/// Where quitting stands, held by [`Shared`] beside the queue.
#[derive(Default)]
pub struct Quitting {
    state: Mutex<State>,
    changed: Condvar,
    /// The app's data folder, held by this Kata alone, where what is left
    /// is kept.
    folder: Mutex<Option<Arc<DataFolder>>>,
    /// What writing the writes kept last time found, to tell once.
    notices: Mutex<Vec<Notice>>,
    /// This session's writes, as kept: the same each time keeping them is
    /// tried, so they are kept once.
    batch: Batch,
}

impl Quitting {
    /// For a session begun at `began_ms`, by the app's clock.
    pub(crate) fn begun_at(began_ms: i64) -> Self {
        Self { batch: Batch::began_at(began_ms), ..Self::default() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, state: State) {
        *self.lock() = state;
        self.changed.notify_all();
    }

    fn folder(&self) -> Option<Arc<DataFolder>> {
        self.folder.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Why writing the writes kept last time stopped short, and what is left.
pub(crate) struct KeptStopped {
    pub(crate) left: Waiting,
    pub(crate) why: String,
    /// The data folder isn't this Kata's alone...
    pub(crate) elsewhere: bool,
    /// ...as it stood down for another Kata, which holds it now.
    pub(crate) stood_down: bool,
}

impl KeptStopped {
    fn by(left: Waiting, why: String) -> Self {
        Self { left, why, elsewhere: false, stood_down: false }
    }
}

impl Shared {
    /// Hold `folder`, the app's data folder, for this Kata alone, locking
    /// it here as well in `local`, a folder on this machine's own disk: what
    /// is left on quitting anyway is kept there, and what was kept there
    /// last time is written. Held until this Kata ends.
    ///
    /// Where neither lock can be had, it opens unguarded: what is left is
    /// kept in a file of this session's own, nothing kept is written, and
    /// the person hears of any that wait.
    ///
    /// # Errors
    /// `Locked` while another Kata holds it, `Disk` when it can't be made:
    /// the library is not opened then, and nothing is kept.
    pub fn hold_folder(&self, folder: &Path, local: &Path) -> Result<(), OpenFailed> {
        self.use_folder(Self::hold(folder, local)?);
        Ok(())
    }

    /// Hold `folder` beside the one in use, which stays held until
    /// [`Shared::use_folder`] takes this in its place: for a switch, so the
    /// library open now is never left unheld while it is still written to.
    ///
    /// # Errors
    /// As [`Shared::hold_folder`].
    pub fn hold(folder: &Path, local: &Path) -> Result<DataFolder, OpenFailed> {
        let failed = |reason| OpenFailed { reason, folder: folder.display().to_string() };
        match DataFolder::hold(folder, local) {
            Ok(held) => {
                // A port a Kata that crashed left behind: forgotten before
                // anything else, so the `kata` command waits for this one to
                // listen rather than send the key to whatever holds it now.
                if let Err(e) = kata_api::listening::record(folder, None) {
                    eprintln!("kata: the port the last Kata listened on can't be forgotten: {e}");
                }
                Ok(held)
            }
            Err(NotHeld::Elsewhere) => Err(failed(OpenFailure::Locked)),
            Err(NotHeld::Disk(e)) => {
                eprintln!("kata: the data folder couldn't be held: {e}");
                Err(failed(OpenFailure::Disk))
            }
        }
    }

    /// The data folder held now: the library actually open, whatever the
    /// libraries list says.
    #[must_use]
    pub fn open_folder(&self) -> Option<PathBuf> {
        self.quitting.folder().map(|f| f.path().to_path_buf())
    }

    /// Keep what is left on quitting anyway in `held`, the data folder
    /// held already, and write from there what was kept last time.
    pub fn use_folder(&self, held: DataFolder) {
        *self.quitting.folder.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(held));
    }

    /// Write what was kept from quitting anyway into `lib`, before it is
    /// shared, and hold what the person should hear of for the page. Only
    /// once the data folder is held, starting no write after
    /// [`unsaved::OPENING_BUDGET`]. What isn't written by then, or can't be
    /// yet (a busy or full disk), is written by the queue before anything
    /// this session queues, and the person hears it is still being saved.
    pub fn replay_kept(self: &Arc<Self>, lib: &mut kata_core::store::Library) {
        self.replay_kept_within(lib, unsaved::OPENING_BUDGET);
    }

    /// As [`Shared::replay_kept`], within `budget`: for tests, one that
    /// never runs out, whatever else the machine is doing.
    pub fn replay_kept_within(
        self: &Arc<Self>,
        lib: &mut kata_core::store::Library,
        budget: std::time::Duration,
    ) {
        let Some(folder) = self.quitting.folder() else { return };
        let mut found = Vec::new();
        match unsaved::replay_at_open(&folder, lib, &mut found, budget) {
            Replayed::Stopped(why) => {
                eprintln!("kata: writes kept from quitting wait to be written: {why}");
                found.push(Notice::StillSaving);
                self.kept_waiting(unsaved::waiting(&folder, Some(lib)));
            }
            Replayed::Paused => {
                found.push(Notice::StillSaving);
                self.kept_waiting(unsaved::waiting(&folder, Some(lib)));
            }
            Replayed::NotRemoved(why) => eprintln!("kata: writes kept from quitting are written: {why}"),
            // Reads that offer cards wait for their answers, and Try again
            // looks for the folder again; this session's own writes go on.
            Replayed::Unguarded if unsaved::any_kept(&folder) => {
                found.push(Notice::KeptWaiting);
                self.kept_unguarded(unsaved::waiting_on(&folder, Some(lib)), folder.stood_down());
            }
            Replayed::Nothing | Replayed::Written | Replayed::SetAside(_) | Replayed::Unguarded => {}
        }
        self.quitting.notices.lock().unwrap_or_else(PoisonError::into_inner).extend(found);
    }

    /// Write what is left of the writes kept last time: `Some` with how
    /// many still wait, and why, if a write failed as a busy disk does, or
    /// the data folder is no longer held alone. One write at a time, the
    /// library let go between, so reads and the person's other changes
    /// aren't held up behind them all. What the person should hear of is
    /// added to `found`.
    pub(crate) fn replay_left(&self, found: &mut Vec<Notice>) -> Option<KeptStopped> {
        let folder = self.quitting.folder()?;
        let mut replaying = match self.with(|lib| Ok(unsaved::begin_replay(&folder, lib, found))) {
            Ok(Ok(replaying)) => replaying,
            Ok(Err(ended)) => return self.replay_ended(&folder, ended),
            Err(e) => return Some(KeptStopped::by(unsaved::waiting_on(&folder, None), message(&e))),
        };
        loop {
            self.make_way();
            match self.with(|lib| Ok(replaying.write_next(&folder, lib, found, &mut |_| ()))) {
                Ok(None) => {}
                Ok(Some(ended)) => return self.replay_ended(&folder, ended),
                Err(e) => return Some(KeptStopped::by(unsaved::waiting_on(&folder, None), message(&e))),
            }
        }
    }

    /// What is left once a replay in `folder` has `ended`, as
    /// [`Shared::replay_left`] tells it.
    fn replay_ended(&self, folder: &DataFolder, ended: Replayed) -> Option<KeptStopped> {
        let waiting = || self.with(|lib| Ok(unsaved::waiting_on(folder, Some(lib)))).unwrap_or_default();
        match ended {
            Replayed::Stopped(why) => Some(KeptStopped::by(waiting(), why)),
            // Another Kata holds the folder now: they wait for one that
            // holds it alone, and this session's writes wait behind them.
            Replayed::Unguarded => Some(KeptStopped {
                elsewhere: true,
                stood_down: folder.stood_down(),
                ..KeptStopped::by(waiting(), "the data folder is no longer this Kata's alone".into())
            }),
            // Written: a file that couldn't be removed holds nothing up.
            Replayed::NotRemoved(why) => {
                eprintln!("kata: writes kept from quitting are written: {why}");
                None
            }
            // Pausing is for opening.
            Replayed::Nothing | Replayed::Written | Replayed::SetAside(_) | Replayed::Paused => None,
        }
    }

    /// Waits, before the library opens, for any `kata` command working on
    /// it directly to finish (it began with Kata closed), and says so once
    /// open if it had to. Called once this Kata holds the folder, so none
    /// begins after.
    pub fn wait_for_commands(&self, folder: &Path) {
        self.wait_for_commands_within(folder, COMMANDS_TIME, || ());
    }

    /// As [`Shared::wait_for_commands`], for at most `most`: for tests.
    /// `waiting` is called once if a command is found at work.
    pub fn wait_for_commands_within(&self, folder: &Path, most: Duration, waiting: impl FnOnce()) {
        match waited_for_commands(folder, most, waiting) {
            Waited::Not => {}
            Waited::Finished => self.tell(Notice::WaitedForCommand { finished: true }),
            Waited::StillAtWork => self.tell(Notice::WaitedForCommand { finished: false }),
        }
    }

    /// As [`Shared::wait_for_commands_within`], before a switch: one still
    /// at work once the wait is up refuses it, as opening would clear what
    /// it has half written, and there is a library to stay on (at launch
    /// there isn't, so it opens anyway).
    ///
    /// # Errors
    /// `Failed` when a command is still at work on it.
    pub fn wait_to_switch(&self, folder: &Path, most: Duration) -> Result<(), CommandError> {
        match waited_for_commands(folder, most, || ()) {
            Waited::Not => Ok(()),
            Waited::Finished => {
                self.tell(Notice::WaitedForCommand { finished: true });
                Ok(())
            }
            Waited::StillAtWork => Err(CommandError::Failed {
                message: "a kata command is still working on that library; open it once it has finished"
                    .into(),
            }),
        }
    }

    fn tell(&self, notice: Notice) {
        self.quitting.notices.lock().unwrap_or_else(PoisonError::into_inner).push(notice);
    }

    /// Once the library is open: what writing the writes kept last time
    /// found, each told once.
    ///
    /// # Errors
    /// `OpenFailed` when the library couldn't be opened.
    pub fn opening_notices(&self) -> Result<Vec<Notice>, CommandError> {
        self.with(|_| Ok(()))?;
        let found =
            std::mem::take(&mut *self.quitting.notices.lock().unwrap_or_else(PoisonError::into_inner));
        self.heard(&found);
        Ok(found)
    }

    /// Record in the kept file that the page heard the files `heard`
    /// couldn't be removed.
    pub(crate) fn record_told(&self, heard: &[String]) {
        if let Some(folder) = self.quitting.folder() {
            unsaved::record_told(&folder, heard);
        }
    }

    /// Whether the app may go now: everything was written or kept.
    pub fn may_quit(&self) -> bool {
        *self.quitting.lock() == State::Going
    }

    /// Asked to quit: write what is queued, in order. `Go` once it is all
    /// written; `Held` with what is left when a write fails.
    pub fn ask_to_quit(&self) -> QuitStep {
        {
            let mut state = self.quitting.lock();
            match *state {
                State::Running => *state = State::Finishing,
                State::Going => return QuitStep::Go,
                State::Finishing | State::Held(_) => return QuitStep::Busy,
            }
        }
        self.finish()
    }

    /// Once the quit is held: what is left unsaved.
    pub fn quit_held(&self) -> Unsaved {
        let mut state = self.quitting.lock();
        loop {
            if let State::Held(unsaved) = *state {
                return unsaved;
            }
            state = self.quitting.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Held: try what is left again. `Go` once it is all written.
    pub fn retry_quit(&self) -> QuitStep {
        {
            let mut state = self.quitting.lock();
            match *state {
                State::Held(_) => *state = State::Finishing,
                State::Going => return QuitStep::Go,
                State::Running | State::Finishing => return QuitStep::Busy,
            }
        }
        self.finish()
    }

    /// Held: keep what is left in the app's data folder, to be written the
    /// next time Kata opens, and let the app go.
    ///
    /// # Errors
    /// `Failed` when it can't be kept (no data folder, or the disk refuses):
    /// the quit stays held and nothing is lost.
    pub fn quit_anyway(&self) -> Result<(), CommandError> {
        {
            let mut state = self.quitting.lock();
            match *state {
                State::Held(_) => *state = State::Finishing,
                State::Going => return Ok(()),
                State::Running | State::Finishing => {
                    return Err(CommandError::Failed { message: "the quit isn't held".into() });
                }
            }
        }
        let kept = self.keep_unsaved();
        let left = self.unsaved();
        self.quitting.set(if left.is_empty() { State::Going } else { State::Held(left) });
        // Not kept: still queued, as they were, and the page asks again.
        kept.map_err(|message| CommandError::Failed { message })
    }

    /// The app is going whatever is said: write what is queued, and keep
    /// what can't be written for the next open. A page's answer still being
    /// carried out (quitting anyway, trying again) is waited for first: its
    /// writes and what it keeps are its own, and nothing is written twice.
    pub fn leave(&self) {
        {
            let mut state = self.quitting.lock();
            loop {
                match *state {
                    State::Finishing => {
                        state = self.quitting.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                    }
                    State::Going => return,
                    State::Running | State::Held(_) => break,
                }
            }
            *state = State::Finishing;
        }
        if !self.drain().is_empty()
            && let Err(message) = self.keep_unsaved()
        {
            eprintln!("kata: writes left on quitting couldn't be kept: {message}");
        }
        self.quitting.set(State::Going);
    }

    fn finish(&self) -> QuitStep {
        let left = self.drain();
        if left.is_empty() {
            self.quitting.set(State::Going);
            QuitStep::Go
        } else {
            self.quitting.set(State::Held(left));
            QuitStep::Held(left)
        }
    }

    /// Keep everything still queued in the data folder's file, then drop
    /// it from the queue; left queued if it can't be kept.
    fn keep_unsaved(&self) -> Result<(), String> {
        let folder = self.quitting.folder().ok_or("there is no data folder to keep them in")?;
        let kept = self.unsaved_items();
        let count = kept.len();
        if let Err(e) = unsaved::keep(&folder, self.quitting.batch, kept) {
            // Nothing was kept: they are the queue's again.
            self.not_kept();
            return Err(format!("{count} writes couldn't be kept: {e}"));
        }
        self.forget_unsaved(count);
        Ok(())
    }
}

/// Waits up to `most` for a `kata` command at work on `folder` directly.
/// A disk that takes no locks has nothing to wait on.
fn waited_for_commands(folder: &Path, most: Duration, waiting: impl FnOnce()) -> Waited {
    kata_api::lock::wait_for_direct_noting(folder, most, waiting).unwrap_or_else(|e| {
        eprintln!("kata: whether a kata command is at work can't be told: {e}");
        Waited::Not
    })
}
