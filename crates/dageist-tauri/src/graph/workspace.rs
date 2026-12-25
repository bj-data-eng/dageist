//! What the host holds while a graph is edited: the core's session, the workspace on disk its
//! edits are saved to, the engine that answers for them, and the order in which they are locked.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use dageist::{Preparations, Session, Workings};
use dageist::{WorkedCache, WorkedCacheStage};
use dageist_engine_client::EngineClient;
use dageist_engine_contract::polars::PolarsEngine;
use dageist_engine_contract::{EngineContext, EngineError, GraphEngine, RequestContext};

use super::{GraphView, graph_view_of};
use crate::budget::Work;
use crate::failure::ErrorView;
use crate::sample_table::open_table::OpenTable;

/// Where the host saves the session's edits.
#[derive(Debug)]
enum Keeping {
    /// Nowhere, as the tests hold a session.
    #[cfg(test)]
    Nowhere,
    /// In a workspace on disk.
    In(Box<dageist::workspace::Workspace>),
    /// In a workspace that was closed as the application exits; an edit made after it is
    /// refused its save.
    Closed,
}

enum SaveFailure {
    Closed,
    OnDisk(dageist::workspace::SaveError),
}

impl SaveFailure {
    fn into_view(self) -> ErrorView {
        match self {
            Self::Closed => ErrorView::new("the workspace is closed, so the edit is not saved"),
            Self::OnDisk(error) => ErrorView::new(format!("saving the workspace: {error}")),
        }
    }
}

#[derive(Default)]
struct Openings {
    folders: BTreeSet<PathBuf>,
    closed: bool,
}

/// What answers the engine's questions for a workspace, and what supervises it.
#[derive(Clone)]
enum Backend {
    /// The supervised worker process, which the application runs on: it is the engine and the
    /// thing that is restarted when it stops.
    Worker(Arc<EngineClient>),
    /// An engine that a test supplies, which a worker supervises only where the test gives it
    /// one, as it does when the engine wraps a worker to observe it.
    #[cfg(test)]
    Fixture {
        engine: Arc<dyn PolarsEngine>,
        worker: Option<Arc<EngineClient>>,
    },
}

impl Backend {
    #[cfg(test)]
    fn fixture(engine: Arc<dyn PolarsEngine>) -> Self {
        Self::Fixture {
            engine,
            worker: None,
        }
    }

    fn engine(&self) -> Arc<dyn PolarsEngine> {
        match self {
            Self::Worker(worker) => Arc::clone(worker) as Arc<dyn PolarsEngine>,
            #[cfg(test)]
            Self::Fixture { engine, .. } => Arc::clone(engine),
        }
    }

    fn worker(&self) -> Option<&Arc<EngineClient>> {
        match self {
            Self::Worker(worker) => Some(worker),
            #[cfg(test)]
            Self::Fixture { worker, .. } => worker.as_ref(),
        }
    }
}

/// What the host holds while a graph is edited: the core's session, and the workspace on disk
/// its edits are saved to. Tauri keeps it as managed state; the bridge keeps it for as long as it
/// runs.
pub struct Workspace {
    backend: Backend,
    session: Arc<Mutex<Session>>,
    pub(super) preparations: Arc<Preparations>,
    opening: Mutex<Openings>,
    open_finished: Condvar,
    /// The workspace on disk, when the session is kept in one. Commands that need both locks
    /// take the session lock first, so that saves are made in the order of the edits.
    kept: Mutex<Keeping>,
    /// The thread of each slow task asked of the workspace, a question of the engine or a save to
    /// disk, which a test of scheduling reads.
    #[cfg(test)]
    slow_work_on: Arc<Mutex<Vec<std::thread::ThreadId>>>,
}

pub(super) struct Opening<'a> {
    workspace: &'a Workspace,
    folder: PathBuf,
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        self.workspace
            .opening
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .folders
            .remove(&self.folder);
        self.workspace.open_finished.notify_all();
    }
}

impl std::fmt::Debug for Workspace {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Workspace")
            .field("session", &self.session)
            .field("preparations", &self.preparations)
            .field("kept", &self.kept)
            .finish_non_exhaustive()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.preparations.retire();
    }
}

impl Workspace {
    /// The selected backend for this workspace and its commands.
    pub fn engine(&self) -> &dyn PolarsEngine {
        #[cfg(test)]
        self.note_slow_work();
        match &self.backend {
            Backend::Worker(worker) => worker.as_ref(),
            #[cfg(test)]
            Backend::Fixture { engine, .. } => engine.as_ref(),
        }
    }

    /// The engine and `request` for an operation that works the graph's documents and rows, which
    /// is all it asks of the engine the workspace holds.
    pub(crate) fn engine_context<'a>(
        &'a self,
        request: &'a RequestContext,
    ) -> EngineContext<'a, dyn GraphEngine> {
        EngineContext::<dyn GraphEngine>::new(self.engine(), request)
    }

    pub(crate) fn worker(&self) -> Option<&Arc<EngineClient>> {
        self.backend.worker()
    }

    /// The table the view has open, which is read through the worker that supervises this
    /// workspace's engine.
    pub(crate) fn open_table(&self) -> OpenTable {
        match &self.backend {
            Backend::Worker(worker) => OpenTable::new(Arc::clone(worker)),
            #[cfg(test)]
            Backend::Fixture {
                worker: Some(worker),
                ..
            } => OpenTable::new(Arc::clone(worker)),
            #[cfg(test)]
            Backend::Fixture { worker: None, .. } => OpenTable::default(),
        }
    }

    pub(crate) fn supervised_engine(&self) -> Result<&Arc<EngineClient>, ErrorView> {
        self.worker().ok_or_else(|| {
            ErrorView::new("engine restart failed: the workspace has no supervised worker")
        })
    }

    fn made(session: Session, backend: Backend, kept: Keeping) -> Self {
        let preparations = Arc::new(Preparations::new(backend.engine(), Work::Graph.budget()));
        Self {
            backend,
            session: Arc::new(Mutex::new(session)),
            preparations,
            opening: Mutex::new(Openings::default()),
            open_finished: Condvar::new(),
            kept: Mutex::new(kept),
            #[cfg(test)]
            slow_work_on: Arc::default(),
        }
    }

    /// The threads that slow work is asked on, from now on, as a test of scheduling sees them.
    #[cfg(test)]
    pub(crate) fn slow_work_on(&self) -> Arc<Mutex<Vec<std::thread::ThreadId>>> {
        Arc::clone(&self.slow_work_on)
    }

    #[cfg(test)]
    fn note_slow_work(&self) {
        self.slow_work_on
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(std::thread::current().id());
    }

    /// A workspace holding `session`, saved nowhere, as the tests hold one.
    #[cfg(test)]
    pub fn of(session: Session, engine: Arc<dyn PolarsEngine>) -> Self {
        Self::made(session, Backend::fixture(engine), Keeping::Nowhere)
    }

    /// This workspace with `worker` supervising its engine, which wraps it, as a test of a
    /// restart holds one.
    #[cfg(all(test, unix))]
    pub fn supervised_by(mut self, worker: Arc<EngineClient>) -> Self {
        if let Backend::Fixture { worker: slot, .. } = &mut self.backend {
            *slot = Some(worker);
        }
        self
    }

    /// A workspace holding `session`, every edit of which is saved to `kept`, as the tests hold
    /// one.
    #[cfg(test)]
    pub fn kept(
        session: Session,
        kept: dageist::workspace::Workspace,
        engine: Arc<dyn PolarsEngine>,
    ) -> Self {
        Self::made(
            session,
            Backend::fixture(engine),
            Keeping::In(Box::new(kept)),
        )
    }

    /// The workspace the application opens on: the sample workspace in the data folder `data`,
    /// made there from the files the application carries the first time, and opened as it was
    /// left after that. Every revision of its session starts at `first_revision`. The engine is
    /// `backend`.
    ///
    /// # Errors
    ///
    /// When the sample cannot be made, or the workspace in its folder cannot be opened.
    fn sample_on(data: &Path, first_revision: u64, backend: Backend) -> Result<Self, ErrorView> {
        let root = crate::sample_workspace::sample_root(data);
        crate::sample_workspace::unpack(&root)?;
        let (kept, saved) = dageist::workspace::Workspace::open(
            &root,
            dageist::unsigned_author(),
            dageist::workspace::Options::default(),
        )
        .map_err(|error| ErrorView::new(format!("opening {}: {error}", root.display())))?;
        Self::holding(kept, saved, &root, first_revision, backend)
    }

    /// The workspace `kept` on disk, which was read from `root` as `saved`.
    fn holding(
        kept: dageist::workspace::Workspace,
        saved: dageist::workspace::Saved,
        root: &Path,
        first_revision: u64,
        backend: Backend,
    ) -> Result<Self, ErrorView> {
        let policy = backend.engine().time_zone_policy();
        let session = Session::from_saved(saved, first_revision, policy)
            .map_err(|error| ErrorView::new(format!("opening {}: {error}", root.display())))?
            .in_folder(kept.root());
        Ok(Self::made(session, backend, Keeping::In(Box::new(kept))))
    }

    /// A new workspace in `copy`, an empty folder or none, made from the workspace files in
    /// `folder`. The files in `folder` are read and never written, so each start on them begins
    /// from the same workspace. Every revision of its session starts at `first_revision`.
    ///
    /// # Errors
    ///
    /// When `folder` does not hold the files of a workspace, or `copy` cannot be made one.
    fn copied_on(
        folder: &Path,
        copy: &Path,
        first_revision: u64,
        backend: Backend,
    ) -> Result<Self, ErrorView> {
        let (kept, saved) = dageist::workspace::Workspace::create_from_folder(
            folder,
            copy,
            dageist::unsigned_author(),
            dageist::workspace::Options::default(),
        )
        .map_err(|error| ErrorView::new(format!("copying {}: {error}", folder.display())))?;
        Self::holding(kept, saved, folder, first_revision, backend)
    }

    /// A copy of the workspace files in `folder` on an engine that a test supplies.
    ///
    /// # Errors
    ///
    /// As [`Self::copied_on`] gives.
    #[cfg(test)]
    pub fn copied(
        folder: &Path,
        copy: &Path,
        first_revision: u64,
        engine: Arc<dyn PolarsEngine>,
    ) -> Result<Self, ErrorView> {
        Self::copied_on(folder, copy, first_revision, Backend::fixture(engine))
    }

    /// A copy of the workspace files in `folder` on the supervised `worker`, which is how the
    /// bridge serves a folder it is given.
    ///
    /// # Errors
    ///
    /// As [`Self::copied_on`] gives.
    pub(crate) fn copied_with_worker(
        folder: &Path,
        copy: &Path,
        first_revision: u64,
        worker: Arc<EngineClient>,
    ) -> Result<Self, ErrorView> {
        Self::copied_on(folder, copy, first_revision, Backend::Worker(worker))
    }

    /// The sample workspace on an engine that a test supplies.
    ///
    /// # Errors
    ///
    /// As [`Self::sample_on`] gives.
    #[cfg(test)]
    pub fn sample(
        data: &Path,
        first_revision: u64,
        engine: Arc<dyn PolarsEngine>,
    ) -> Result<Self, ErrorView> {
        Self::sample_on(data, first_revision, Backend::fixture(engine))
    }

    /// The sample workspace on the supervised `worker`, which is how the application runs.
    ///
    /// # Errors
    ///
    /// As [`Self::sample_on`] gives.
    pub(crate) fn sample_with_worker(
        data: &Path,
        first_revision: u64,
        worker: Arc<EngineClient>,
    ) -> Result<Self, ErrorView> {
        Self::sample_on(data, first_revision, Backend::Worker(worker))
    }

    /// Saves the live session while its guard keeps edits in order.
    pub(crate) fn save(&self, session: &Session, message: &str) -> Result<(), ErrorView> {
        self.persist(session, message)
            .map_err(SaveFailure::into_view)
    }

    /// Installs a graph or document edit once it is committed.
    ///
    /// After a late save error the candidate is already authoritative. Retire pending
    /// preparations and return the original failure before publishing anything from this edit.
    pub(crate) fn save_candidate(
        &self,
        live: &mut MutexGuard<'_, Session>,
        candidate: Session,
        message: &str,
    ) -> Result<(), ErrorView> {
        match self.persist(&candidate, message) {
            Ok(()) => {
                **live = candidate;
                Ok(())
            }
            Err(error @ SaveFailure::OnDisk(dageist::workspace::SaveError::AfterCommit { .. })) => {
                **live = candidate;
                self.preparations.cancel_pending();
                Err(error.into_view())
            }
            Err(error) => Err(error.into_view()),
        }
    }

    fn persist(&self, session: &Session, message: &str) -> Result<(), SaveFailure> {
        #[cfg(test)]
        self.note_slow_work();
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        match &mut *kept {
            #[cfg(test)]
            Keeping::Nowhere => Ok(()),
            Keeping::In(kept) => kept
                .save(&session.saved(), message)
                .map(drop)
                .map_err(SaveFailure::OnDisk),
            Keeping::Closed => Err(SaveFailure::Closed),
        }
    }

    /// Opens the workspace on disk in `folder` in place of the one held, with every revision of
    /// its session starting at `first_revision`, and closes the one held, packing it whole. The
    /// workspace is read and worked out before anything is let go. Opening the workspace held
    /// keeps it as it is.
    ///
    /// # Errors
    ///
    /// When `folder` holds no workspace this application reads, the engine could not work it out,
    /// or the application is closing.
    #[cfg(test)]
    pub(crate) fn open(
        &self,
        folder: &Path,
        first_revision: u64,
        work_out: impl FnOnce(&Session) -> Result<Workings, EngineError>,
    ) -> Result<GraphView, ErrorView> {
        self.open_with_worked(folder, first_revision, |session, _| {
            work_out(session).map(|workings| (workings, None))
        })
    }

    pub(super) fn open_with_worked(
        &self,
        folder: &Path,
        first_revision: u64,
        work_out: impl FnOnce(&Session, &WorkedCache) -> Result<WorkedView, EngineError>,
    ) -> Result<GraphView, ErrorView> {
        let closing = || ErrorView::new("the application is closing, so no workspace is opened");
        let requested = folder.canonicalize().ok();
        // Another command opening the same folder waits for this one to publish or give up
        // its disk lock. Openings of other folders and other commands can proceed meanwhile.
        let _opening = requested
            .clone()
            .map(|folder| self.begin_open(folder, || {}).ok_or_else(closing))
            .transpose()?;
        let same = {
            let session = self.lock();
            let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            match &*kept {
                Keeping::Closed => return Err(closing()),
                Keeping::In(held) if requested.as_deref() == Some(held.root()) => {
                    let (generation, cache) = self.preparations.worked_snapshot();
                    Some((session.clone(), generation, cache))
                }
                _ => None,
            }
        };
        if let Some((session, generation, cache)) = same {
            let (workings, stage) = work_out(&session, &cache)?;
            let graph = graph_view_of(&session, &workings);
            if let Some(stage) = stage {
                WorkedSnapshot {
                    session,
                    generation,
                    cache,
                }
                .publish(self, stage);
            }
            let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            return if matches!(*kept, Keeping::Closed) {
                Err(closing())
            } else {
                Ok(graph)
            };
        }
        let (opened, saved) = dageist::workspace::Workspace::open(
            requested.as_deref().unwrap_or(folder),
            dageist::unsigned_author(),
            dageist::workspace::Options::default(),
        )
        .map_err(|error| ErrorView::new(format!("opening {}: {error}", folder.display())))?;
        let read = Session::from_saved(saved, first_revision, self.engine().time_zone_policy())
            .map_err(|error| ErrorView::new(format!("opening {}: {error}", folder.display())))?
            .in_folder(opened.root());
        let cache: Arc<WorkedCache> = Arc::default();
        let (workings, mut stage) = work_out(&read, &cache)?;
        let graph = graph_view_of(&read, &workings);
        let cache_ready = stage
            .as_mut()
            .is_some_and(WorkedCacheStage::revalidate_files);
        let mut session = self.lock();
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*kept, Keeping::Closed) {
            return Err(closing());
        }
        *session = read;
        let held = std::mem::replace(&mut *kept, Keeping::In(Box::new(opened)));
        let retired = self
            .preparations
            .replace_worked_workspace(true, Arc::clone(&cache));
        if cache_ready && let Some(stage) = &mut stage {
            cache.publish(stage, self.engine());
        }
        if let Keeping::In(held) = held {
            // The workspace let go is closed as the application would close it on exit. One that
            // cannot be packed keeps its loose objects, which its next close packs; the opening
            // has been made all the same, so the failure is told, not answered.
            if let Err(error) = held.close() {
                eprintln!("dageist: the workspace let go was not packed: {error}");
            }
        }
        drop(kept);
        drop(session);
        drop(retired);
        Ok(graph)
    }

    pub(super) fn begin_open(
        &self,
        folder: PathBuf,
        before_wait: impl FnOnce(),
    ) -> Option<Opening<'_>> {
        let opening = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
        let mut before_wait = Some(before_wait);
        let mut opening = self
            .open_finished
            .wait_while(opening, |opening| {
                let waiting = !opening.closed && opening.folders.contains(&folder);
                if waiting && let Some(before_wait) = before_wait.take() {
                    before_wait();
                }
                waiting
            })
            .unwrap_or_else(PoisonError::into_inner);
        if opening.closed {
            return None;
        }
        opening.folders.insert(folder.clone());
        Some(Opening {
            workspace: self,
            folder,
        })
    }

    /// Whether the workspace held is the one in `folder`.
    #[cfg(test)]
    pub(super) fn holds(&self, folder: &Path) -> bool {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        matches!((&*kept, folder.canonicalize()), (Keeping::In(held), Ok(asked)) if held.root() == asked)
    }

    /// Closes the workspace on disk, packing it whole, once the edit being made is done. An edit
    /// made after it is refused its save.
    ///
    /// # Errors
    ///
    /// When the workspace cannot be packed.
    pub fn close(&self) -> Result<(), ErrorView> {
        let session = self.lock();
        let retired = self
            .preparations
            .replace_worked_workspace(false, Arc::default());
        let kept = {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            let mut opening = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
            opening.closed = true;
            std::mem::replace(&mut *kept, Keeping::Closed)
        };
        self.open_finished.notify_all();
        let result = match kept {
            Keeping::In(kept) => kept
                .close()
                .map_err(|error| ErrorView::new(format!("closing the workspace: {error}"))),
            _ => Ok(()),
        };
        drop(session);
        drop(retired);
        result
    }

    /// The session, locked for as long as the guard is held. Hold it only to read or make an edit.
    /// Work a graph out on a [`worked_snapshot`](Self::worked_snapshot), so that reading files does
    /// not keep other commands waiting.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The working inputs of the workspace and the worker that prepares them.
    pub(crate) fn preparations(&self) -> &Arc<Preparations> {
        &self.preparations
    }

    pub(crate) fn preparation_session(&self) -> &Arc<Mutex<Session>> {
        &self.session
    }

    #[cfg(all(test, unix))]
    pub(crate) fn preparation_snapshot(&self) -> (Session, u64) {
        let session = self.lock();
        let generation = self.preparations.generation();
        (session.clone(), generation)
    }

    /// A copy of the session as it is now, to work out or read without holding the lock, with the
    /// worked-result cache and its generation. Every view of the copy carries the revisions it was
    /// taken at, so a later edit made on it is checked against the session as it is then.
    pub(crate) fn worked_snapshot(&self) -> WorkedSnapshot {
        let live = self.lock();
        let (generation, cache) = self.preparations.worked_snapshot();
        WorkedSnapshot {
            session: live.clone(),
            generation,
            cache,
        }
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Session {
        self.lock().clone()
    }
}

pub(crate) struct WorkedSnapshot {
    pub(crate) session: Session,
    pub(crate) generation: u64,
    pub(crate) cache: Arc<WorkedCache>,
}

impl WorkedSnapshot {
    pub(crate) fn publish(&self, workspace: &Workspace, mut stage: WorkedCacheStage) {
        if stage.revalidate_files() {
            let live = workspace.lock();
            if self.is_current(workspace, &live) {
                self.cache.publish(&mut stage, workspace.engine());
            }
        }
    }

    pub(crate) fn is_current(&self, workspace: &Workspace, live: &Session) -> bool {
        workspace.preparations.current_workspace(self.generation) && self.session.same_work(live)
    }
}

/// What working a session gives: its workings, and the stage of the cache they filled.
pub(super) type WorkedView = (Workings, Option<WorkedCacheStage>);
