// SPDX-License-Identifier: AGPL-3.0-or-later
//! The imports under way: each file or text the Import screen is given,
//! read once into its own scratch folder, planned as often as a choice
//! changes, then applied on a thread of its own. The page knows an import
//! only by its number: a chosen file's bytes come in as chunks, a dropped
//! file's path stays here, and nothing sent back names a path.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use kata_core::event::EntityRef;
use kata_core::ids::CollectionId;
use kata_core::model::CardKind;
use kata_core::store::media::{MEDIA_BYTES, is_image_name, stored_as};
use kata_core::store::{Library, SourceState};
use kata_import::apply::{self, LibraryAccess, link_images};
use kata_import::file::{self, Format, Source};
use kata_import::plan::{self, Choices};
use kata_import::text::{self, TextSource};
use kata_import::{ImportError, Limits, PackageFiles};

use crate::commands::CommandError;
use crate::import_check::{NotesOf, NotesView};
use crate::import_table::{CardAsView, CardRowView, Planned, Reading, Shown, TagView};
use crate::import_view::{self, ColumnRole, ColumnsView, InFileView, PlanOptions, PlanView, RunView};

/// What an import is known by to the page.
pub type ImportId = u32;

pub use kata_import::file::{EXTENSIONS, NOT_A_FORMAT};

/// Rows shown to choose columns by.
const SAMPLE_ROWS: usize = 3;

/// How many imports may be open at once; opening another lets go of the
/// oldest that isn't running.
pub const MAX_OPEN: usize = 8;

/// Start with a plan made before another import wrote.
const STALE: &str =
    "Another import wrote to the library since this plan was made. Check it again, then import.";
/// Start with a plan that isn't the latest.
const CHANGED: &str = "The plan has changed since. Check it again, then import.";
/// Start while another import is writing.
const RUNNING: &str = "Another import is still running. Wait for it to finish, then import this file.";
/// A dropped package moved or replaced between its plan and Import.
const MOVED: &str = "The file has moved or changed since it was read. Drop it again.";
const TOO_MANY: &str = "Too many imports are running. Wait for one to finish, then try again.";

const PANICKED: &str =
    "Something went wrong while importing. The cards that came in before it are kept; try the rest again.";

fn unreadable(message: impl Into<String>) -> CommandError {
    CommandError::Unreadable { message: message.into() }
}

fn import_error(e: &ImportError) -> CommandError {
    unreadable(e.to_string())
}

/// Where an import's input stands.
enum Input {
    /// A chosen file arriving in chunks.
    Receiving {
        file: fs::File,
        path: PathBuf,
        size: u64,
        got: u64,
    },
    /// A whole file: received, or dropped.
    File(PathBuf),
    Text(String),
}

enum Run {
    Waiting,
    Running(RunView),
    Done(RunView),
}

/// The latest plan built.
#[derive(Clone)]
struct Latest {
    version: u32,
    /// The imports' writes count when it began.
    writes: u32,
    /// None once the file is read differently than it was for it.
    planned: Option<Arc<Planned>>,
}

struct Session {
    /// The file's name, as the page shows it; empty for pasted text.
    name: String,
    format: Format,
    /// Its own scratch folder.
    dir: PathBuf,
    input: Mutex<Input>,
    read: Mutex<Option<Reading>>,
    latest: Mutex<Option<Latest>>,
    /// What the package's images would be stored as, once looked at.
    names: Mutex<apply::StoredNames>,
    /// The last version handed out; each plan asked for takes the next.
    versions: AtomicU32,
    run: Mutex<Run>,
    /// The file's size and modified time when it was read, so a package
    /// reopened to import is known to be the one planned.
    stamp: Mutex<Option<Stamp>>,
    stop: AtomicBool,
    /// Set, under the run lock, once the import is chosen to be let go, so
    /// it never starts after that.
    let_go: AtomicBool,
}

/// Where an import's scratch folder keeps the pictures shown before it.
const SHOWN: &str = "shown";

/// The largest picture shown beside a note's words, in bytes.
const SMALL_PICTURE: u64 = 2 << 20;

/// An import's pictures, made ready to show one at a time.
struct Pictures<'a> {
    imports: &'a Imports,
    session: &'a Session,
    /// The package, once it's opened for the first picture not ready yet.
    files: Option<PackageFiles>,
    /// Opening it was tried: one that can't be isn't tried for each picture.
    is_tried: bool,
    largest: u64,
}

impl<'a> Pictures<'a> {
    fn new(imports: &'a Imports, session: &'a Session, largest: u64) -> Self {
        Pictures { imports, session, files: None, is_tried: false, largest }
    }

    /// The address of the package's picture `name`, as it would be stored;
    /// none for one it lacks, or Kata wouldn't keep.
    fn of(&mut self, name: &str) -> Option<String> {
        let entry = lock(&self.session.read).as_ref().and_then(|read| read.picture(name))?;
        if entry.size > self.largest {
            return None;
        }
        if let Some(link) = lock(&self.session.names).get(name).cloned().flatten()
            && link.strip_prefix("media/").is_some_and(|n| self.session.dir.join(SHOWN).join(n).is_file())
        {
            return Some(link);
        }
        if !self.is_tried {
            self.is_tried = true;
            self.files = self.imports.files(self.session).ok().flatten();
        }
        let bytes = self.files.as_mut()?.media(&entry.entry, MEDIA_BYTES as u64).ok().flatten()?;
        let link = show(&self.session.dir, &bytes)?;
        lock(&self.session.names).insert(name.to_owned(), Some(link.clone()));
        Some(link)
    }
}

/// Numbers pictures being written, so no two share a file.
static PARTS: AtomicU32 = AtomicU32::new(0);

/// Keeps `bytes` in an import's scratch folder to be shown from, and gives
/// the address they would be stored under; none for no picture Kata keeps.
fn show(dir: &Path, bytes: &[u8]) -> Option<String> {
    let link = stored_as(bytes)?;
    let name = link.strip_prefix("media/").filter(|name| is_image_name(name))?;
    let path = dir.join(SHOWN).join(name);
    if !path.is_file() {
        fs::create_dir_all(dir.join(SHOWN)).ok()?;
        // Whole before it has its name: another page may be asking for it.
        let part = dir.join(format!("{name}.{}", PARTS.fetch_add(1, Ordering::Relaxed)));
        let is_kept = fs::write(&part, bytes).and_then(|()| fs::rename(&part, &path)).is_ok();
        if !is_kept {
            let _ = fs::remove_file(&part);
            return None;
        }
    }
    Some(link)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many [`Imports`] this run has made, so each has a scratch part of its own.
static MADE: AtomicU32 = AtomicU32::new(0);

/// An import's turn to write, given back when dropped.
pub struct WriteClaim {
    writing: Arc<AtomicU32>,
    writes: Arc<AtomicU32>,
}

impl Drop for WriteClaim {
    fn drop(&mut self) {
        // Written, then let go: a plan made from now counts what it wrote.
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.writing.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Every import this run of the app holds.
pub struct Imports {
    /// The folder every Kata's imports share.
    shared: PathBuf,
    /// This Kata's own part of it, so a second one never touches its files.
    scratch: PathBuf,
    limits: Limits,
    next: AtomicU32,
    sessions: Mutex<HashMap<ImportId, Arc<Session>>>,
    /// Imports writing now, let-go ones included.
    writing: Arc<AtomicU32>,
    /// Moved on as each import starts and ends writing: a plan begun at
    /// another count may count as new what has been written since.
    writes: Arc<AtomicU32>,
    /// The last file dropped on the window, waiting for the screen to ask.
    dropped: Mutex<Option<ImportId>>,
}

impl Imports {
    /// Imports kept in `scratch`. What an import cut short left there is
    /// cleared by [`Imports::clear_left`], once this Kata holds the library
    /// (a second Kata, which can't, never clears the first's).
    #[must_use]
    pub fn new(scratch: PathBuf, limits: Limits) -> Imports {
        Imports {
            scratch: scratch.join(format!("{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::SeqCst))),
            shared: scratch,
            limits,
            next: AtomicU32::new(1),
            sessions: Mutex::new(HashMap::new()),
            writing: Arc::new(AtomicU32::new(0)),
            writes: Arc::new(AtomicU32::new(0)),
            dropped: Mutex::new(None),
        }
    }

    /// The one turn to write, for an import planned and written in one go
    /// elsewhere (the `kata` command's): held until the claim is dropped,
    /// it keeps the screen's imports from starting meanwhile and makes a
    /// plan begun before it stale, as an import of the screen's own does.
    ///
    /// # Errors
    /// `BadInput` with the running words while another import writes.
    pub fn claim(&self) -> Result<WriteClaim, CommandError> {
        let _starting = lock(&self.sessions);
        if self.writing.load(Ordering::SeqCst) > 0 {
            return Err(CommandError::BadInput { message: RUNNING.into() });
        }
        self.writing.fetch_add(1, Ordering::SeqCst);
        self.writes.fetch_add(1, Ordering::SeqCst);
        Ok(WriteClaim { writing: Arc::clone(&self.writing), writes: Arc::clone(&self.writes) })
    }

    /// Clears what an import cut short by a quit left in the scratch folder.
    pub fn clear_left(&self) {
        let _ = fs::remove_dir_all(&self.shared);
    }

    fn add(
        &self,
        name: String,
        format: Format,
        input: impl FnOnce(&Path) -> Result<Input, CommandError>,
    ) -> Result<ImportId, CommandError> {
        self.make_room()?;
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let dir = self.scratch.join(id.to_string());
        fs::create_dir_all(&dir).map_err(|e| CommandError::Failed { message: e.to_string() })?;
        let input = match input(&dir) {
            Ok(input) => input,
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let session = Session {
            name,
            format,
            dir,
            input: Mutex::new(input),
            read: Mutex::new(None),
            latest: Mutex::new(None),
            names: Mutex::new(HashMap::new()),
            versions: AtomicU32::new(0),
            run: Mutex::new(Run::Waiting),
            stamp: Mutex::new(None),
            stop: AtomicBool::new(false),
            let_go: AtomicBool::new(false),
        };
        lock(&self.sessions).insert(id, Arc::new(session));
        Ok(id)
    }

    /// Lets go of the oldest import that isn't running while
    /// [`MAX_OPEN`] are open.
    fn make_room(&self) -> Result<(), CommandError> {
        loop {
            let oldest = {
                let sessions = lock(&self.sessions);
                if sessions.len() < MAX_OPEN {
                    return Ok(());
                }
                Self::claim_oldest_idle(&sessions)
            };
            let Some(oldest) = oldest else {
                return Err(CommandError::BadInput { message: TOO_MANY.into() });
            };
            self.forget(oldest);
        }
    }

    /// The oldest import that isn't running, marked to be let go while its
    /// run is locked, so a Start racing this is refused rather than run
    /// unseen once the import has gone.
    fn claim_oldest_idle(sessions: &HashMap<ImportId, Arc<Session>>) -> Option<ImportId> {
        let mut ids: Vec<ImportId> = sessions.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter().find(|id| {
            let session = &sessions[id];
            let run = lock(&session.run);
            let idle = !matches!(*run, Run::Running(_));
            if idle {
                session.let_go.store(true, Ordering::SeqCst);
            }
            idle
        })
    }

    fn largest(&self, format: Format) -> u64 {
        match format {
            Format::Anki | Format::Mochi | Format::Excel => self.limits.package_bytes,
            Format::Text | Format::Notes => self.limits.text_bytes,
        }
    }

    /// Start receiving a chosen file of `size` bytes named `name`.
    ///
    /// # Errors
    /// `Unreadable` for a kind of file Kata doesn't read, or one too large.
    pub fn begin(&self, name: &str, size: u64) -> Result<ImportId, CommandError> {
        let name = file_name(name);
        let format = Format::of(&name).ok_or_else(|| unreadable(NOT_A_FORMAT))?;
        if size > self.largest(format) {
            return Err(import_error(&ImportError::TooLarge { what: "the file" }));
        }
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("bin").to_ascii_lowercase();
        self.add(name, format, |dir| {
            let path = dir.join(format!("file.{ext}"));
            let file =
                fs::File::create(&path).map_err(|e| CommandError::Failed { message: e.to_string() })?;
            // An empty file is whole at once; the reader says what's wrong with it.
            Ok(if size == 0 { Input::File(path) } else { Input::Receiving { file, path, size, got: 0 } })
        })
    }

    /// The next chunk of a chosen file; the last one makes it whole.
    ///
    /// # Errors
    /// `BadId`; `BadInput` past the size it was begun with, or once whole.
    pub fn chunk(&self, id: ImportId, bytes: &[u8]) -> Result<(), CommandError> {
        let session = self.session(id)?;
        let mut input = lock(&session.input);
        let Input::Receiving { file, path, size, got } = &mut *input else {
            return Err(CommandError::BadInput { message: "the file is already whole".into() });
        };
        let len = bytes.len() as u64;
        if *got + len > *size {
            return Err(CommandError::BadInput { message: "more bytes than the file was begun with".into() });
        }
        file.write_all(bytes).map_err(|e| CommandError::Failed { message: e.to_string() })?;
        *got += len;
        if *got == *size {
            file.sync_all().map_err(|e| CommandError::Failed { message: e.to_string() })?;
            *input = Input::File(path.clone());
        }
        Ok(())
    }

    /// A file dropped on the window: kept here as a waiting import if it
    /// is a regular file (not a link) of a kind Kata reads, within the
    /// limit. Its path never leaves this struct.
    pub fn drop_path(&self, path: &Path) -> Option<ImportId> {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.file_type().is_file() {
            return None;
        }
        let name = file_name(path.file_name()?.to_str()?);
        let format = Format::of(&name)?;
        if meta.len() > self.largest(format) {
            return None;
        }
        let path = path.to_path_buf();
        let id = self.add(name, format, |_| Ok(Input::File(path))).ok()?;
        // One the screen never took is let go: only the last drop is asked for.
        let untaken = lock(&self.dropped).replace(id);
        if let Some(untaken) = untaken {
            self.forget(untaken);
        }
        Some(id)
    }

    /// The file dropped since the screen last asked, once.
    pub fn take_dropped(&self) -> Option<ImportId> {
        lock(&self.dropped).take()
    }

    /// Pasted text, read as a text file is.
    ///
    /// # Errors
    /// `Unreadable` past the text limit.
    pub fn text(&self, text: String) -> Result<ImportId, CommandError> {
        if text.len() as u64 > self.limits.text_bytes {
            return Err(import_error(&ImportError::TooLarge { what: "too much text" }));
        }
        self.add(String::new(), Format::Text, |_| Ok(Input::Text(text)))
    }

    fn session(&self, id: ImportId) -> Result<Arc<Session>, CommandError> {
        lock(&self.sessions).get(&id).cloned().ok_or_else(|| CommandError::BadId { id: id.to_string() })
    }

    /// The import's plan for `options`, read from its file the first time.
    ///
    /// # Errors
    /// `BadId`; `BadInput` while the file is still arriving; `Unreadable`
    /// with the reader's words for a file it can't read; the library's own.
    pub fn plan<L: LibraryAccess>(
        &self,
        id: ImportId,
        options: &PlanOptions,
        library: &L,
    ) -> Result<PlanView, CommandError> {
        let session = self.session(id)?;
        // Taken before waiting for the read, so a plan asked for later is
        // never replaced by one asked for earlier that finishes after it.
        let version = session.versions.fetch_add(1, Ordering::SeqCst) + 1;
        let writes = self.writes.load(Ordering::SeqCst);
        let mut read = lock(&session.read);
        if read.is_none() {
            *read = Some(Reading::new(self.read(&session)?));
        }
        let Some(read) = read.as_mut() else { unreachable!("read just above") };
        let known = match &read.source {
            Source::Package(package) => {
                let prefix = plan::source_prefix(package.source);
                library.with(|lib| lib.sources(prefix)).map_err(CommandError::from)?
            }
            Source::Text(_) | Source::Notes(_) => HashMap::new(),
        };
        if read.settle(&known) {
            // The last plan's rows name notes by their place, and this one may
            // fail before it takes over.
            if let Some(latest) = &mut *lock(&session.latest) {
                latest.planned = None;
            }
        }
        let (names, taken) = library
            .with(|lib| Ok((collection_names(lib)?, lib.loose_decks_in_use()?)))
            .map_err(CommandError::from)?;
        let choices = Choices { taken, ..options.choices(&names) };
        let mut roles = Vec::new();
        let (plan, columns) = match &read.source {
            Source::Package(package) => {
                let now = library.with(|lib| Ok(lib.now_ms())).map_err(CommandError::from)?;
                let Some(index) = read.index() else { unreachable!("made with the package") };
                (plan::build_with(package, index, &known, &choices, now), None)
            }
            Source::Text(source) => {
                roles = match &options.roles {
                    Some(roles) => roles.iter().map(|&r| r.into()).collect(),
                    None => text::guess_roles(&source.rows, source.header),
                };
                let known = known_rows(library, &source.name)?;
                let plan = plan::build_text(source, &roles, CardKind::Basic, &known, choices.clone());
                (plan, Some(columns(source, &roles)))
            }
            Source::Notes(source) => {
                let known = known_rows(library, &source.name)?;
                (plan::build_notes(source, &known, choices.clone()), None)
            }
        };
        let in_file = match &read.source {
            Source::Package(package) => {
                let (reviews, images) = plan::in_file(package);
                InFileView { reviews, images }
            }
            Source::Text(_) | Source::Notes(_) => InFileView::default(),
        };
        let name = |id| names.get(&id).cloned().unwrap_or_default();
        let held = |notes: &[usize]| read.held(notes);
        let view = import_view::plan_view(&plan, &choices, &session.name, options.again, name, columns, held);
        let comes_back = library
            .with(|lib| {
                apply::puts_back(
                    &plan,
                    || self.files(&session).ok().flatten(),
                    &mut lock(&session.names),
                    lib,
                )
            })
            .map_err(CommandError::from)?
            .into_iter()
            .map(|b| b.name)
            .collect();
        let mut latest = lock(&session.latest);
        if latest.as_ref().is_none_or(|latest| latest.version < version) {
            let planned = Some(Arc::new(Planned { plan, choices, roles }));
            *latest = Some(Latest { version, writes, planned });
        }
        Ok(PlanView { version, in_file, comes_back, ..view })
    }

    /// What `ask` makes of the file as read and its latest plan.
    fn planned<T>(&self, id: ImportId, ask: impl FnOnce(&Reading, &Planned) -> T) -> Result<T, CommandError> {
        let session = self.session(id)?;
        let read = lock(&session.read);
        let plan = lock(&session.latest).as_ref().and_then(|latest| latest.planned.clone());
        match (read.as_ref(), plan) {
            (Some(read), Some(plan)) => Ok(ask(read, &plan)),
            _ => Err(CommandError::BadInput { message: "no plan yet".into() }),
        }
    }

    /// The rows of the cards in the deck at `path` itself, from the
    /// `from`th, as the latest plan has them.
    ///
    /// # Errors
    /// `BadId`; `BadInput` with no plan yet.
    pub fn cards<L: LibraryAccess>(
        &self,
        id: ImportId,
        path: &[String],
        from: usize,
        count: usize,
        library: &L,
    ) -> Result<Vec<CardRowView>, CommandError> {
        self.planned(id, |read, plan| read.cards(plan, path, from, count, library))?
    }

    /// One card as the latest plan brings it in, or leaves it here, with its
    /// pictures ready to show; none if it can't come in.
    ///
    /// # Errors
    /// `BadId`; `BadInput` with no plan yet.
    pub fn card<L: LibraryAccess>(
        &self,
        id: ImportId,
        path: &[String],
        key: &str,
        library: &L,
    ) -> Result<Option<CardAsView>, CommandError> {
        let shown = self.planned(id, |read, plan| read.preview(plan, path, key, library))??;
        let Some(Shown { mut card, images, inline }) = shown else { return Ok(None) };
        if images.is_empty() && inline.is_empty() {
            return Ok(Some(card));
        }
        let session = self.session(id)?;
        let stored: HashMap<String, String> = {
            let mut pictures = Pictures::new(self, &session, u64::MAX);
            images.iter().filter_map(|name| Some((name.clone(), pictures.of(name)?))).collect()
        };
        let written: Vec<Option<String>> = inline.iter().map(|bytes| show(&session.dir, bytes)).collect();
        let lost = images.len() - stored.len() + written.iter().filter(|link| link.is_none()).count();
        card.images = u32::try_from(lost).unwrap_or(u32::MAX);
        for side in [&mut card.front, &mut card.back, &mut card.extra] {
            link_images(side, &stored, &written);
        }
        Ok(Some(card))
    }

    /// The notes `of` names with their fields, from the `from`th, as the
    /// latest plan has them, their pictures ready to show.
    ///
    /// # Errors
    /// `BadId`; `BadInput` with no plan yet.
    pub fn notes(
        &self,
        id: ImportId,
        of: &NotesOf,
        from: usize,
        count: usize,
    ) -> Result<NotesView, CommandError> {
        let mut page = self.planned(id, |read, plan| read.notes(plan, of, from, count))?;
        let session = self.session(id)?;
        let mut pictures = Pictures::new(self, &session, SMALL_PICTURE);
        for field in page.notes.iter_mut().flat_map(|note| &mut note.fields) {
            if let Some(name) = &field.picture
                && let Some(link) = pictures.of(name)
            {
                field.picture = Some(link);
            }
        }
        Ok(page)
    }

    /// The file of a picture shown before it's imported, by the name it
    /// would be kept under.
    pub fn picture(&self, name: &str) -> Option<PathBuf> {
        if !is_image_name(name) {
            return None;
        }
        let sessions = lock(&self.sessions);
        sessions.values().map(|session| session.dir.join(SHOWN).join(name)).find(|path| path.is_file())
    }

    /// Every tag on a row of the latest plan's table, left out or not.
    ///
    /// # Errors
    /// `BadId`; `BadInput` with no plan yet.
    pub fn tags(
        &self,
        id: ImportId,
        path: &[String],
        card: Option<&str>,
    ) -> Result<Vec<TagView>, CommandError> {
        self.planned(id, |_, plan| plan.tags(path, card))
    }

    /// The package's files, for its pictures.
    fn files(&self, session: &Session) -> Result<Option<PackageFiles>, ImportError> {
        let path = match &*lock(&session.input) {
            Input::File(path) => Some(path.clone()),
            Input::Receiving { .. } | Input::Text(_) => None,
        };
        opened(session.format, path.as_deref(), &self.limits)
    }

    fn read(&self, session: &Session) -> Result<Source, CommandError> {
        let input = lock(&session.input);
        let path = match &*input {
            Input::Receiving { .. } => {
                return Err(CommandError::BadInput { message: "the file is still arriving".into() });
            }
            Input::Text(text) => return Ok(Source::Text(text::read(text.as_bytes(), ""))),
            Input::File(path) => path.clone(),
        };
        drop(input);
        *lock(&session.stamp) = Some(stamp_of(&path)?);
        // A chosen file is kept here under a name of Kata's own, so what it
        // holds is named after the file the person chose.
        file::read(&path, &session.name, session.format, &self.limits, &session.dir)
            .map_err(|e| import_error(&e))
    }

    /// Start writing the import's plan `version`, on a thread of its own.
    ///
    /// # Errors
    /// `BadId`; `BadInput` with no plan yet, for a version that isn't the
    /// latest (the page shows a plan since built again), or once started.
    pub fn start<L: LibraryAccess + Send + Sync + 'static>(
        &self,
        id: ImportId,
        version: u32,
        library: Arc<L>,
    ) -> Result<(), CommandError> {
        let session = self.session(id)?;
        let latest = lock(&session.latest)
            .clone()
            .ok_or_else(|| CommandError::BadInput { message: "no plan yet".into() })?;
        let Some(planned) = latest.planned.filter(|_| latest.version == version) else {
            return Err(CommandError::BadInput { message: CHANGED.into() });
        };
        let path = match &*lock(&session.input) {
            Input::File(path) => Some(path.clone()),
            _ => None,
        };
        // A package is opened again to import: it must be the file planned.
        if let (Format::Anki | Format::Mochi, Some(path)) = (session.format, &path)
            && stamp_of(path).ok() != *lock(&session.stamp)
        {
            return Err(unreadable(MOVED));
        }
        {
            // One import writes at a time: held while this one is marked
            // running, so two can't both find none running.
            let _starting = lock(&self.sessions);
            if self.writing.load(Ordering::SeqCst) > 0 {
                return Err(CommandError::BadInput { message: RUNNING.into() });
            }
            if self.writes.load(Ordering::SeqCst) != latest.writes {
                return Err(CommandError::BadInput { message: STALE.into() });
            }
            let mut run = lock(&session.run);
            if session.let_go.load(Ordering::SeqCst) {
                return Err(CommandError::BadId { id: id.to_string() });
            }
            if !matches!(*run, Run::Waiting) {
                return Err(CommandError::BadInput { message: "already started".into() });
            }
            let total = u32::try_from(planned.plan.cards.len()).unwrap_or(u32::MAX);
            *run = Run::Running(RunView::Running { done: 0, total, stage: "media" });
            self.writing.fetch_add(1, Ordering::SeqCst);
            self.writes.fetch_add(1, Ordering::SeqCst);
        }
        let (writing, writes) = (Arc::clone(&self.writing), Arc::clone(&self.writes));
        let limits = self.limits;
        std::thread::spawn(move || {
            let total = u32::try_from(planned.plan.cards.len()).unwrap_or(u32::MAX);
            // A bug that panics ends the run as failed, never leaving it
            // running for ever; each batch is one transaction, so what came
            // in before it stays whole.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut files = opened(session.format, path.as_deref(), &limits)?;
                let progress = |p| *lock(&session.run) = Run::Running(import_view::running(p));
                apply::apply(&planned.plan, files.as_mut(), library.as_ref(), &progress, &session.stop)
            }));
            let names = match &result {
                Ok(Ok(_)) => library.with(|lib| collection_names(lib)).unwrap_or_default(),
                _ => HashMap::new(),
            };
            // Let go before Done shows, so whoever waits on it has the
            // library to themselves.
            drop(library);
            // Written, before Done shows: a plan made once it shows counts
            // this import's cards as here.
            writes.fetch_add(1, Ordering::SeqCst);
            writing.fetch_sub(1, Ordering::SeqCst);
            *lock(&session.run) = Run::Done(match result {
                Ok(Ok(done)) => RunView::Done {
                    summary: import_view::summary(&done, total, |id| {
                        names.get(&id).cloned().unwrap_or_default()
                    }),
                },
                Ok(Err(e)) => RunView::Failed { message: e.to_string() },
                Err(_) => RunView::Failed { message: PANICKED.into() },
            });
        });
        Ok(())
    }

    /// How the import is going.
    ///
    /// # Errors
    /// `BadId`.
    pub fn progress(&self, id: ImportId) -> Result<RunView, CommandError> {
        let session = self.session(id)?;
        Ok(match &*lock(&session.run) {
            Run::Waiting => RunView::Waiting,
            Run::Running(view) | Run::Done(view) => view.clone(),
        })
    }

    /// Stop the import after the batch being written.
    ///
    /// # Errors
    /// `BadId`.
    pub fn stop(&self, id: ImportId) -> Result<(), CommandError> {
        self.session(id)?.stop.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Let the import go, and its scratch folder with it. One still
    /// running is stopped after its batch; its thread keeps the files it
    /// has open until then.
    pub fn forget(&self, id: ImportId) {
        let session = lock(&self.sessions).remove(&id);
        if let Some(session) = session {
            session.let_go.store(true, Ordering::SeqCst);
            session.stop.store(true, Ordering::SeqCst);
            let _ = fs::remove_dir_all(&session.dir);
        }
        let mut dropped = lock(&self.dropped);
        if *dropped == Some(id) {
            *dropped = None;
        }
    }

    /// The import's scratch folder, for tests.
    #[must_use]
    pub fn scratch_of(&self, id: ImportId) -> Option<PathBuf> {
        lock(&self.sessions).get(&id).map(|s| s.dir.clone())
    }
}

/// The last part of a name as the page gave it, so a name can't reach
/// outside the scratch folder, cut to [`NAME_CHARS`] with its extension
/// (which says what kind of file it is) kept.
fn file_name(name: &str) -> String {
    let last: String =
        name.rsplit(['/', '\\']).next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
    if last.chars().count() <= NAME_CHARS {
        return last;
    }
    let ext = Path::new(&last)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| e.chars().count() < NAME_CHARS / 2)
        .map_or_else(String::new, |e| format!(".{e}"));
    last.chars().take(NAME_CHARS - ext.chars().count()).chain(ext.chars()).collect()
}

/// The longest file name kept, in characters.
const NAME_CHARS: usize = 200;

/// A file's size and modified time.
type Stamp = (u64, Option<std::time::SystemTime>);

/// The package at `path`, for a format whose pictures are read from it.
fn opened(format: Format, path: Option<&Path>, limits: &Limits) -> Result<Option<PackageFiles>, ImportError> {
    match (format, path) {
        (Format::Anki, Some(path)) => PackageFiles::open(path, limits).map(Some),
        (Format::Mochi, Some(path)) => PackageFiles::open_attachments(path, limits).map(Some),
        _ => Ok(None),
    }
}

fn stamp_of(path: &Path) -> Result<Stamp, CommandError> {
    let meta = fs::metadata(path).map_err(|e| import_error(&e.into()))?;
    Ok((meta.len(), meta.modified().ok()))
}

/// The library's cards from rows of the file named `name`, by their key;
/// none for pasted text.
fn known_rows<L: LibraryAccess>(
    library: &L,
    name: &str,
) -> Result<HashMap<String, SourceState>, CommandError> {
    file::known_rows(library, name).map_err(CommandError::from)
}

/// Every collection's name, archived ones included.
fn collection_names(lib: &Library) -> kata_core::Result<HashMap<CollectionId, String>> {
    let mut names: HashMap<CollectionId, String> =
        lib.collections()?.into_iter().map(|c| (c.id, c.name)).collect();
    names.extend(lib.archived()?.into_iter().filter_map(|a| match a.what {
        EntityRef::Collection(id) => Some((id, a.name)),
        _ => None,
    }));
    Ok(names)
}

/// A text file's columns, for the page to choose what each holds.
fn columns(source: &TextSource, roles: &[text::Role]) -> ColumnsView {
    let rows = &source.rows;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    ColumnsView {
        names: if source.header {
            rows.first().cloned().unwrap_or_default()
        } else {
            (1..=width).map(|i| format!("Column {i}")).collect()
        },
        roles: roles.iter().map(|&role| ColumnRole::from(role)).collect(),
        sample: rows.iter().skip(usize::from(source.header)).take(SAMPLE_ROWS).cloned().collect(),
    }
}

#[cfg(test)]
mod tests {
    use kata_core::clock::ManualClock;
    use kata_core::event::SourceMark;
    use kata_core::model::NewCard;
    use kata_core::store::{ImportBatch, ImportCard, ImportCollection};
    use kata_import::{Note, NoteType, Package, SourceCard, SourceKind, SourceState, Template};

    use super::*;

    /// A library that can be read so many times, then never again.
    struct Failing<'l>(&'l Mutex<Library>, AtomicU32);

    impl LibraryAccess for Failing<'_> {
        fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
            let left = self.1.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
            left.map_err(|_| kata_core::CoreError::InvalidInput("made up".into()))?;
            self.0.with(f)
        }
    }

    const BOXES: [&str; 2] = [
        "{{c1::image-occlusion:rect:left=.1:top=.1:width=.1:height=.1}}",
        "{{c2::image-occlusion:rect:left=.5:top=.1:width=.1:height=.1}}",
    ];

    /// Two notes joined from the parts of one picture, asked apart.
    fn parts_of_a_picture() -> Package {
        let note = |id: i64, guid: &str, header: &str| Note {
            id,
            guid: guid.into(),
            mid: 8,
            modified_s: 5,
            fields: vec![
                BOXES[usize::try_from(id - 1).unwrap()].into(),
                "<img src=\"cell.png\">".into(),
                header.into(),
            ],
            tags: Vec::new(),
        };
        let card = |note: i64| SourceCard {
            id: note * 10,
            note,
            deck: 1,
            ord: u32::try_from(note - 1).unwrap(),
            state: SourceState::New,
            suspended: false,
        };
        let front = "{{Header}}{{Image}}".to_owned();
        Package {
            source: SourceKind::Anki,
            name: "made-up".into(),
            decks: [(1, vec!["Cells".to_owned()])].into(),
            types: [(
                8,
                NoteType {
                    name: "Image Occlusion Enhanced".into(),
                    fields: ["Shapes", "Image", "Header"].map(str::to_owned).to_vec(),
                    templates: vec![Template { name: "1".into(), back: front.clone(), front }],
                    css: String::new(),
                    cloze: false,
                },
            )]
            .into(),
            notes: vec![note(1, "ioe:a1-ao", "X?"), note(2, "ioe:a1-ao-2", "Y?")],
            cards: vec![card(1), card(2)],
            reviews: Vec::new(),
            media: std::collections::BTreeMap::new(),
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_plan_that_fails_never_leaves_the_last_one_beside_a_file_it_was_not_made_from() {
        let dir = tempfile::tempdir().unwrap();
        let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
        let library = Arc::new(Mutex::new(
            Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(0))).unwrap(),
        ));
        let id = imports.text(String::new()).unwrap();
        let session = imports.session(id).unwrap();
        let read = Reading::new(Source::Package(Box::new(parts_of_a_picture())));
        *lock(&session.read) = Some(read);
        let options = PlanOptions::default();
        imports.plan(id, &options, library.as_ref()).unwrap();
        let cells = ["Cells".to_owned()];
        assert_eq!(imports.cards(id, &cells, 0, 10, library.as_ref()).unwrap().len(), 2);
        // Another device's card asks both parts, so the file is read as one.
        let card = ImportCard {
            matched: None,
            take_fields: true,
            keep_edits: true,
            deck: cells.to_vec(),
            here: Vec::new(),
            new: NewCard {
                kind: CardKind::Picture,
                front: format!("![](cell.png)\n\n{}\n{}", BOXES[0], BOXES[1]),
                back: String::new(),
                extra: String::new(),
                tags: Vec::new(),
            },
            source: Some(SourceMark { id: "anki:ioe:a1-ao".into(), version: 1 }),
            added: None,
            suspended: false,
            reviews: Vec::new(),
        };
        let batch = ImportBatch {
            collection: ImportCollection::New("Made up".into()),
            cards: vec![card],
            started_ms: 0,
        };
        library.with(|lib| lib.import_batch(&batch)).unwrap();
        // The latest plan was the 99th asked for.
        lock(&session.latest).as_mut().unwrap().version = 99;
        imports.plan(id, &options, &Failing(&library, AtomicU32::new(1))).unwrap_err();
        // The two rows it had are of notes that are one now.
        let rows = || imports.cards(id, &cells, 0, 10, library.as_ref());
        rows().unwrap_err();
        let start = imports.start(id, 99, Arc::clone(&library)).unwrap_err();
        assert!(matches!(&start, CommandError::BadInput { message } if message == CHANGED), "{start:?}");
        // One asked for before it never takes its place, but one after does.
        imports.plan(id, &options, library.as_ref()).unwrap();
        rows().unwrap_err();
        session.versions.store(99, Ordering::SeqCst);
        imports.plan(id, &options, library.as_ref()).unwrap();
        assert_eq!(rows().unwrap().len(), 1);
    }

    #[test]
    fn an_import_let_go_to_make_room_never_starts() {
        let dir = tempfile::tempdir().unwrap();
        let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
        let library = Arc::new(Mutex::new(
            Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(0))).unwrap(),
        ));
        let id = imports.text("front,back\n".into()).unwrap();
        let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
        // Chosen to be let go, then started before it has gone.
        assert_eq!(Imports::claim_oldest_idle(&lock(&imports.sessions)), Some(id));
        assert!(imports.start(id, plan.version, library).is_err());
    }

    #[test]
    fn a_plan_made_before_an_import_from_elsewhere_is_stale_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
        let library = Arc::new(Mutex::new(
            Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(0))).unwrap(),
        ));
        let id = imports.text("front,back\none,first\n".into()).unwrap();
        let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
        // The kata command's import writes: the screen's can't start.
        let elsewhere = imports.claim().unwrap();
        let running = imports.start(id, plan.version, Arc::clone(&library)).unwrap_err();
        assert!(matches!(&running, CommandError::BadInput { message } if message == RUNNING), "{running:?}");
        drop(elsewhere);
        // Its plan may count as new what that import wrote: plan again.
        let stale = imports.start(id, plan.version, library).unwrap_err();
        assert!(matches!(&stale, CommandError::BadInput { message } if message == STALE), "{stale:?}");
    }
}
