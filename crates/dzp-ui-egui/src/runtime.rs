//! Direct, platform-independent bridge between the egui shell and the raster engine.
//!
//! The UI owns this runtime and calls the session directly. No JNI handles,
//! command queue, Bitmap, or Kotlin adapter is involved.

mod tools;
pub use tools::RasterTool;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_brush::{
    BrushTip, MAX_BRUSH_SIZE, MIN_BRUSH_SIZE, PressureCurve, StylusInput, TiltDynamics,
};
use core_model::raster_layer::LayerId;
use core_model::{
    CanvasSize, Document, DocumentMode, Engine, EngineConfig, Handle, MAX_JOURNAL_RECORD_BYTES,
    RecoveryJournal, RecoverySnapshot, Result, RpxError,
};
use core_session::{DrawingSession, MemoryUsage, new_shared_raster_drawing_session};

const DEFAULT_CANVAS_WIDTH: u32 = 2048;
const DEFAULT_CANVAS_HEIGHT: u32 = 2048;
/// Maximum reusable CPU presentation buffer; separate from document/stroke/history budgets.
const MAX_EDITOR_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_FLATTENED_EXPORT_BYTES: usize = 256 * 1024 * 1024;
pub const LAYER_PREVIEW_EDGE: usize = 48;
const MAX_THUMBNAIL_BYTES: usize = 4 * 1024 * 1024;
const PROJECT_DIRECTORY: &str = "projects";
const AUTOSAVE_DIRECTORY: &str = "autosaves";
const JOURNAL_DIRECTORY: &str = "journals";
const AUTOSAVE_DEBOUNCE: Duration = Duration::from_secs(2);

fn checked_frame_buffer_len(width: u32, height: u32, budget_bytes: usize) -> Result<usize> {
    if width == 0 || height == 0 {
        return Err(RpxError::InvalidArgument(
            "render target dimensions must be positive".into(),
        ));
    }

    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| RpxError::InvalidArgument("render target size overflow".into()))?;
    if byte_len > budget_bytes {
        return Err(RpxError::ResourceLimit {
            requested_bytes: byte_len,
            budget_bytes,
        });
    }
    Ok(byte_len)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl DirtyRect {
    fn union(self, other: Self) -> Self {
        let left = self.x.min(other.x);
        let top = self.y.min(other.y);
        let right = self
            .x
            .saturating_add(self.width)
            .max(other.x.saturating_add(other.width));
        let bottom = self
            .y
            .saturating_add(self.height)
            .max(other.y.saturating_add(other.height));
        Self {
            x: left,
            y: top,
            width: right.saturating_sub(left),
            height: bottom.saturating_sub(top),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayerSummary {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrushSettings {
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub flow: f32,
    pub color: [u8; 4],
    pub tip: BrushTip,
    pub angle_degrees: f32,
    pub pressure_curve: PressureCurve,
    pub tilt_dynamics: TiltDynamics,
    pub eraser: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSummary {
    pub handle: Handle,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub layer_count: usize,
    pub active: bool,
    pub saved: bool,
    pub recovered: bool,
}

#[derive(Clone)]
struct DocumentStorage {
    id: u64,
    project_path: PathBuf,
    autosave_path: PathBuf,
    journal_path: PathBuf,
    journal_base_path: PathBuf,
    journal_ready: bool,
    recovery_snapshot: RecoverySnapshot,
    recovered: bool,
}

fn storage_paths(work_dir: &Path, id: u64) -> (PathBuf, PathBuf, PathBuf) {
    (
        work_dir
            .join(PROJECT_DIRECTORY)
            .join(format!("project-{id}.rpx")),
        work_dir
            .join(AUTOSAVE_DIRECTORY)
            .join(format!("autosave-{id}.rpx")),
        work_dir
            .join(JOURNAL_DIRECTORY)
            .join(format!("journal-{id}.wal")),
    )
}

fn scan_storage_ids(directory: &Path, prefix: &str) -> Result<BTreeMap<u64, PathBuf>> {
    let mut files = BTreeMap::new();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => return Err(RpxError::Io(error.to_string())),
    };
    for entry in entries {
        let entry = entry.map_err(|error| RpxError::Io(error.to_string()))?;
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("rpx") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        let Some(raw_id) = stem.strip_prefix(prefix) else {
            continue;
        };
        let Ok(id) = raw_id.parse::<u64>() else {
            continue;
        };
        if id != 0 {
            files.insert(id, path);
        }
    }
    Ok(files)
}

fn next_storage_id(ids: &BTreeSet<u64>) -> Result<u64> {
    ids.last()
        .copied()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| RpxError::Internal("persistent document ID space exhausted".into()))
}

fn autosave_is_newer(project: &Path, autosave: &Path) -> bool {
    let Ok(autosave_time) = fs::metadata(autosave).and_then(|meta| meta.modified()) else {
        return false;
    };
    match fs::metadata(project).and_then(|meta| meta.modified()) {
        Ok(project_time) => autosave_time > project_time,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

/// Owns one live raster document and its editor session for the lifetime of the UI.
pub struct EditorRuntime {
    // The Engine owns the process-wide 512 MiB unique-tile budget and registry.
    engine: Engine,
    document_handle: Handle,
    sessions: HashMap<Handle, DrawingSession>,
    document: Arc<Mutex<Document>>,
    session: DrawingSession,
    frame_rgba: Vec<u8>,
    frame_size: [u32; 2],
    dirty_rect: Option<DirtyRect>,
    active_stroke_rect: Option<DirtyRect>,
    last_pointer: Option<(f32, f32)>,
    tool: RasterTool,
    tool_start: Option<(f32, f32)>,
    storage: HashMap<Handle, DocumentStorage>,
    projects_dir: PathBuf,
    autosaves_dir: PathBuf,
    journals_dir: PathBuf,
    next_document_id: u64,
    dirty_since: HashMap<Handle, Instant>,
    layer_preview_epoch: u64,
    startup_warning: Option<String>,
    persistence_warning: Option<String>,
}

fn make_session(document: &Document) -> Result<DrawingSession> {
    let canvas = document.canvas();
    let mut session = new_shared_raster_drawing_session(canvas.width(), canvas.height());
    for layer in document.layer_ids().iter().copied() {
        session.add_layer(layer);
    }
    if let Some(active_layer) = document.layer_ids().last().copied() {
        session.set_active_layer(document, active_layer)?;
    }
    Ok(session)
}

impl EditorRuntime {
    /// Creates a sparse 2048×2048 raster document with one editable layer.
    pub fn new(work_dir: impl AsRef<Path>) -> Result<Self> {
        Self::with_canvas_size(work_dir, DEFAULT_CANVAS_WIDTH, DEFAULT_CANVAS_HEIGHT)
    }

    /// Creates a durable Rust document store and restores projects/autosaves on launch.
    /// Only occupied tiles are loaded and every payload remains charged to the Engine's
    /// shared 512 MiB tile budget.
    pub fn with_canvas_size(
        work_dir: impl AsRef<Path>,
        canvas_width: u32,
        canvas_height: u32,
    ) -> Result<Self> {
        let canvas = CanvasSize::new(canvas_width, canvas_height)?;
        let work_dir = work_dir.as_ref();
        let projects_dir = work_dir.join(PROJECT_DIRECTORY);
        let autosaves_dir = work_dir.join(AUTOSAVE_DIRECTORY);
        let journals_dir = work_dir.join(JOURNAL_DIRECTORY);
        fs::create_dir_all(&projects_dir).map_err(|error| RpxError::Io(error.to_string()))?;
        fs::create_dir_all(&autosaves_dir).map_err(|error| RpxError::Io(error.to_string()))?;
        fs::create_dir_all(&journals_dir).map_err(|error| RpxError::Io(error.to_string()))?;
        let engine = Engine::new(EngineConfig::new(work_dir))?;

        let project_files = scan_storage_ids(&projects_dir, "project-")?;
        let autosave_files = scan_storage_ids(&autosaves_dir, "autosave-")?;
        let mut ids = BTreeSet::new();
        ids.extend(project_files.keys().copied());
        ids.extend(autosave_files.keys().copied());
        let next_document_id = next_storage_id(&ids)?;
        let mut storage = HashMap::new();
        let mut sessions = HashMap::new();
        let mut first: Option<(Handle, Arc<Mutex<Document>>, DrawingSession)> = None;
        let mut warnings = Vec::new();

        for id in ids {
            let (project_path, autosave_path, journal_path) = storage_paths(work_dir, id);
            let has_project = project_files.contains_key(&id);
            let has_autosave = autosave_files.contains_key(&id);
            let prefer_autosave =
                has_autosave && (!has_project || autosave_is_newer(&project_path, &autosave_path));
            let preferred_path = if prefer_autosave {
                autosave_path.clone()
            } else {
                project_path.clone()
            };
            // Always prefer the newest checkpoint first. A journal that still
            // matches an older RPX must never make us discard a newer, valid
            // autosave (for example, when checkpoint commit succeeded but WAL
            // rebase was interrupted).
            let mut source_path = preferred_path;
            let mut recovered = source_path == autosave_path;
            let mut handle = match engine.open_rpx(&source_path) {
                Ok(handle) => handle,
                Err(autosave_error) if source_path == autosave_path && has_project => {
                    warnings.push(format!(
                        "Autosave for project {id} could not be restored ({autosave_error}); the last saved project was opened instead"
                    ));
                    source_path = project_path.clone();
                    recovered = false;
                    let _ = fs::remove_file(&autosave_path);
                    match engine.open_rpx(&source_path) {
                        Ok(handle) => handle,
                        Err(project_error) => {
                            warnings
                                .push(format!("Project {id} could not be opened: {project_error}"));
                            continue;
                        }
                    }
                }
                Err(error) => {
                    warnings.push(format!(
                        "Project/recovery file {id} could not be opened: {error}"
                    ));
                    continue;
                }
            };

            // Only replay a WAL whose fingerprint matches the checkpoint that
            // was actually selected and successfully opened. Never fall back
            // to an older checkpoint just because the journal matches it.
            let mut journal_matches_source = false;
            if journal_path.is_file() {
                match RecoveryJournal::matches_base(&journal_path, &source_path, id) {
                    Ok(true) => journal_matches_source = true,
                    Ok(false) => warnings.push(format!(
                        "Recovery journal for project {id} did not match the newest valid checkpoint; the stale journal was not replayed"
                    )),
                    Err(error) => warnings.push(format!(
                        "Recovery journal for project {id} could not be checked ({error}); it was not replayed"
                    )),
                }
            }

            let mut journal_ready = false;
            let mut journal_was_corrupt = false;
            if journal_matches_source && journal_path.is_file() {
                let document = engine.document(handle)?;
                let replay_result = {
                    let mut guard = document
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    RecoveryJournal::replay(&journal_path, &source_path, id, &mut guard)
                };
                match replay_result {
                    Ok(sequence) => {
                        recovered |= sequence != 0;
                        journal_ready = true;
                    }
                    Err(error) => {
                        warnings.push(format!(
                            "Recovery journal for project {id} was rejected ({error}); the last valid RPX checkpoint was restored"
                        ));
                        journal_was_corrupt = true;
                        let _ = engine.close_document(handle);
                        match engine.open_rpx(&source_path) {
                            Ok(reopened) => handle = reopened,
                            Err(reopen_error) => {
                                warnings.push(format!(
                                    "Project {id} could not be reopened after journal rejection: {reopen_error}"
                                ));
                                continue;
                            }
                        }
                    }
                }
            }

            if !journal_ready {
                if journal_path.exists() {
                    let diagnostic = if journal_was_corrupt {
                        journal_path.with_extension("wal.corrupt")
                    } else {
                        journal_path.with_extension("wal.stale")
                    };
                    if let Err(error) = fs::rename(&journal_path, diagnostic) {
                        warnings.push(format!(
                            "Old recovery journal for project {id} could not be archived: {error}"
                        ));
                    }
                }
                match RecoveryJournal::reset(&journal_path, &source_path, id) {
                    Ok(()) => journal_ready = true,
                    Err(error) => warnings.push(format!(
                        "Recovery journal for project {id} could not be initialized: {error}"
                    )),
                }
            }

            let document = engine.document(handle)?;
            let (session, recovery_snapshot) = {
                let guard = document
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                (make_session(&guard)?, RecoverySnapshot::capture(&guard)?)
            };
            storage.insert(
                handle,
                DocumentStorage {
                    id,
                    project_path,
                    autosave_path,
                    journal_path,
                    journal_base_path: source_path,
                    journal_ready,
                    recovery_snapshot,
                    recovered,
                },
            );
            if first.is_some() {
                sessions.insert(handle, session);
            } else {
                first = Some((handle, Arc::clone(&document), session));
            }
        }

        let (document_handle, document, session) = if let Some(first) = first {
            first
        } else {
            let handle = engine.create_document("Untitled", DocumentMode::Raster, canvas)?;
            let layer_id = match engine.add_layer(handle, "Layer 1".to_owned()) {
                Ok(id) => id,
                Err(error) => {
                    let _ = engine.close_document(handle);
                    return Err(error);
                }
            };
            let document = engine.document(handle)?;
            let mut session = new_shared_raster_drawing_session(canvas_width, canvas_height);
            session.add_layer(LayerId(layer_id));
            {
                let guard = document
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                session.set_active_layer(&guard, LayerId(layer_id))?;
            }
            (handle, document, session)
        };

        let mut runtime = Self {
            engine,
            document_handle,
            sessions,
            document,
            session,
            frame_rgba: Vec::new(),
            frame_size: [0, 0],
            dirty_rect: None,
            active_stroke_rect: None,
            last_pointer: None,
            tool: RasterTool::Freehand,
            tool_start: None,
            storage,
            projects_dir,
            autosaves_dir,
            journals_dir,
            next_document_id,
            dirty_since: HashMap::new(),
            layer_preview_epoch: 0,
            startup_warning: if warnings.is_empty() {
                None
            } else {
                Some(warnings.join("; "))
            },
            persistence_warning: None,
        };

        // The first-run empty canvas is a valid project recovery point too.
        if !runtime.storage.contains_key(&runtime.document_handle) {
            runtime.register_new_storage(runtime.document_handle)?;
            runtime.save_persistent_document(runtime.document_handle)?;
        }
        Ok(runtime)
    }

    fn register_new_storage(&mut self, handle: Handle) -> Result<()> {
        let id = self.next_document_id;
        self.next_document_id = self
            .next_document_id
            .checked_add(1)
            .ok_or_else(|| RpxError::Internal("persistent document ID space exhausted".into()))?;
        let project_path = self.projects_dir.join(format!("project-{id}.rpx"));
        let autosave_path = self.autosaves_dir.join(format!("autosave-{id}.rpx"));
        let journal_path = self.journals_dir.join(format!("journal-{id}.wal"));
        let document = self.engine.document(handle)?;
        let recovery_snapshot = {
            let guard = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            RecoverySnapshot::capture(&guard)?
        };
        self.storage.insert(
            handle,
            DocumentStorage {
                id,
                project_path: project_path.clone(),
                autosave_path,
                journal_path,
                journal_base_path: project_path,
                journal_ready: false,
                recovery_snapshot,
                recovered: false,
            },
        );
        Ok(())
    }

    /// Appends a tile/metadata delta before allowing the event loop to return.
    /// A failed append is surfaced to the UI and the full RPX autosave remains
    /// scheduled as a bounded fallback.
    fn mark_document_dirty(&mut self, handle: Handle) {
        self.layer_preview_epoch = self.layer_preview_epoch.wrapping_add(1);
        self.dirty_since.insert(handle, Instant::now());
        let current = match self.engine.document(handle) {
            Ok(document) => {
                let guard = document
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                match RecoverySnapshot::capture(&guard) {
                    Ok(snapshot) => snapshot,
                    Err(error) => {
                        self.persistence_warning = Some(format!(
                            "Incremental recovery snapshot failed; a full autosave is scheduled: {error}"
                        ));
                        return;
                    }
                }
            }
            Err(error) => {
                self.persistence_warning = Some(format!(
                    "Incremental recovery could not access the document; a full autosave is scheduled: {error}"
                ));
                return;
            }
        };

        let Some(storage) = self.storage.get(&handle) else {
            self.persistence_warning = Some(
                "Incremental recovery has no persistent document identity; a full autosave is scheduled".into(),
            );
            return;
        };
        let journal_path = storage.journal_path.clone();
        let base_path = storage.journal_base_path.clone();
        let document_id = storage.id;
        let journal_ready = storage.journal_ready;
        let previous = storage.recovery_snapshot.clone();

        if !journal_ready {
            match RecoveryJournal::reset(&journal_path, &base_path, document_id) {
                Ok(()) => {
                    if let Some(record) = self.storage.get_mut(&handle) {
                        record.journal_ready = true;
                    }
                }
                Err(error) => {
                    self.persistence_warning = Some(format!(
                        "Incremental recovery journal could not be initialized; a full autosave is scheduled: {error}"
                    ));
                    return;
                }
            }
        }

        let delta = match previous.encode_delta(&current) {
            Ok(delta) => delta,
            Err(RpxError::ResourceLimit {
                requested_bytes,
                budget_bytes,
            }) => {
                if let Err(error) = self.autosave_document(handle) {
                    self.persistence_warning = Some(format!(
                        "Large edit needs a checkpoint ({requested_bytes} bytes, limit {budget_bytes}) and autosave failed: {error}"
                    ));
                }
                return;
            }
            Err(error) => {
                self.persistence_warning = Some(format!(
                    "Incremental recovery delta could not be encoded; a full autosave is scheduled: {error}"
                ));
                return;
            }
        };

        let Some(delta) = delta else {
            if let Some(record) = self.storage.get_mut(&handle) {
                record.recovery_snapshot = current;
            }
            return;
        };
        if delta.len() > MAX_JOURNAL_RECORD_BYTES {
            if let Err(error) = self.autosave_document(handle) {
                self.persistence_warning = Some(format!(
                    "Large edit checkpoint failed; recovery remains at the previous committed state: {error}"
                ));
            }
            return;
        }
        match RecoveryJournal::append(&journal_path, document_id, &delta) {
            Ok(_) => {
                if let Some(record) = self.storage.get_mut(&handle) {
                    record.recovery_snapshot = current;
                }
            }
            Err(error) => {
                self.persistence_warning = Some(format!(
                    "Incremental recovery write failed; a full autosave is scheduled: {error}"
                ));
            }
        }
    }

    fn autosave_document(&mut self, handle: Handle) -> Result<()> {
        let storage = self.storage.get(&handle).cloned().ok_or_else(|| {
            RpxError::Internal("document has no persistent storage identity".into())
        })?;
        self.engine.save_rpx(handle, &storage.autosave_path)?;
        let document = self.engine.document(handle)?;
        let recovery_snapshot = {
            let guard = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            RecoverySnapshot::capture(&guard)?
        };
        let reset_result =
            RecoveryJournal::reset(&storage.journal_path, &storage.autosave_path, storage.id);
        if let Some(record) = self.storage.get_mut(&handle) {
            record.journal_base_path = storage.autosave_path;
            record.recovery_snapshot = recovery_snapshot;
            record.journal_ready = reset_result.is_ok();
        }
        if let Err(error) = reset_result {
            // The checkpoint is already durable. Keep it as the recovery source;
            // the next edit retries journal initialization before appending.
            self.persistence_warning = Some(format!(
                "Autosave checkpoint succeeded, but the journal could not be rebased: {error}"
            ));
        }
        self.dirty_since.remove(&handle);
        Ok(())
    }

    /// Saves documents after a short quiet period. A failed write is retried after
    /// the same debounce interval rather than spinning the Android event loop.
    pub fn autosave_if_due(&mut self) -> Result<bool> {
        let now = Instant::now();
        let due: Vec<Handle> = self
            .dirty_since
            .iter()
            .filter_map(|(handle, changed)| {
                (now.duration_since(*changed) >= AUTOSAVE_DEBOUNCE).then_some(*handle)
            })
            .collect();
        let mut saved = false;
        for handle in due {
            if let Err(error) = self.autosave_document(handle) {
                self.dirty_since.insert(handle, Instant::now());
                return Err(error);
            }
            saved = true;
        }
        Ok(saved)
    }

    pub fn autosave_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        self.dirty_since
            .values()
            .map(|changed| AUTOSAVE_DEBOUNCE.saturating_sub(now.duration_since(*changed)))
            .min()
    }

    pub fn startup_warning(&self) -> Option<&str> {
        self.startup_warning.as_deref()
    }

    /// Returns and clears the most recent persistence warning for the UI.
    pub fn take_persistence_warning(&mut self) -> Option<String> {
        self.persistence_warning.take()
    }

    /// Returns and clears a non-fatal warning raised when a committed stroke
    /// could not be retained in the bounded Undo/Redo history.
    pub fn take_history_warning(&mut self) -> bool {
        self.session.take_history_warning()
    }

    /// Writes a canonical RPX checkpoint and rebases the journal only after
    /// the replacement project has been atomically committed.
    pub fn save_persistent_document(&mut self, handle: Handle) -> Result<()> {
        if handle == self.document_handle && self.session.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before saving".into(),
            ));
        }
        if handle == self.document_handle && self.has_active_stroke() {
            self.stroke_end()?;
        }
        let storage = self.storage.get(&handle).cloned().ok_or_else(|| {
            RpxError::Internal("document has no persistent storage identity".into())
        })?;
        self.engine.save_rpx(handle, &storage.project_path)?;
        match fs::remove_file(&storage.autosave_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(RpxError::Io(error.to_string())),
        }
        let document = self.engine.document(handle)?;
        let recovery_snapshot = {
            let guard = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            RecoverySnapshot::capture(&guard)?
        };
        let reset_result =
            RecoveryJournal::reset(&storage.journal_path, &storage.project_path, storage.id);
        if let Some(record) = self.storage.get_mut(&handle) {
            record.journal_base_path = storage.project_path;
            record.recovery_snapshot = recovery_snapshot;
            record.journal_ready = reset_result.is_ok();
            record.recovered = false;
        }
        if let Err(error) = reset_result {
            // The canonical project is already durable; the next edit retries
            // journal initialization against this new base before any append.
            self.persistence_warning = Some(format!(
                "Project save succeeded, but the recovery journal could not be rebased: {error}"
            ));
        }
        self.dirty_since.remove(&handle);
        Ok(())
    }

    pub fn save_active_document(&mut self) -> Result<()> {
        self.save_persistent_document(self.document_handle)
    }

    /// Starts a Rust-owned bounded image-import preview for the active raster document.
    pub fn begin_image_import(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
        let document = self.document.clone();
        let mut document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session
            .begin_image_import(&mut document, width, height, rgba)?;
        drop(document);
        self.mark_full_frame_dirty();
        Ok(())
    }

    /// Starts a preview using an already-owned decoder buffer (no intermediate full copy).
    pub fn begin_image_import_owned(
        &mut self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<()> {
        let document = self.document.clone();
        let mut document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session
            .begin_image_import_owned(&mut document, width, height, rgba)?;
        drop(document);
        self.mark_full_frame_dirty();
        Ok(())
    }

    /// Commits the transformed import as one new layer and one history operation.
    pub fn apply_image_import(&mut self, layer_name: &str) -> Result<u64> {
        let document = self.document.clone();
        let mut document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let layer = self.session.apply_image_import(&mut document, layer_name)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(layer.0)
    }

    pub fn cancel_image_import(&mut self) {
        self.session.cancel_image_import();
        self.mark_full_frame_dirty();
    }

    pub fn image_import_quad_screen(&self) -> Result<[f32; 8]> {
        self.session.image_import_quad_screen()
    }

    pub fn update_image_import_quad_from_screen(&mut self, points: [f32; 8]) -> Result<()> {
        self.session.update_image_import_quad_from_screen(points)?;
        self.mark_full_frame_dirty();
        Ok(())
    }

    pub fn document_handle(&self) -> Handle {
        self.document_handle
    }

    /// Renders the current document into a reusable opaque RGBA8 editor buffer.
    /// The CPU compositor remains the pixel-correct reference path.
    pub fn render_frame(&mut self, width: u32, height: u32) -> Result<()> {
        // Reject oversized targets before dirty marking or any presentation-buffer allocation.
        let byte_len = checked_frame_buffer_len(width, height, MAX_EDITOR_FRAME_BYTES)?;

        // eframe may call `ui` on idle frames. Keep the cached CPU buffer/GL texture
        // and skip the full CPU compositor when neither pixels nor dimensions changed.
        if self.frame_size == [width, height] && self.dirty_rect.is_none() {
            return Ok(());
        }

        if self.frame_size != [width, height] {
            self.mark_dirty_rect(DirtyRect {
                x: 0,
                y: 0,
                width,
                height,
            });
        }
        if self.frame_rgba.len() != byte_len {
            self.frame_rgba
                .try_reserve_exact(byte_len.saturating_sub(self.frame_rgba.len()))
                .map_err(|error| {
                    RpxError::Internal(format!("unable to reserve editor frame: {error}"))
                })?;
            self.frame_rgba.resize(byte_len, 0);
        }

        let document = self.document.clone();
        let document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.prepare_viewport(&document, width, height);
        let dirty = self.dirty_rect.unwrap_or(DirtyRect {
            x: 0,
            y: 0,
            width,
            height,
        });
        self.session.render_editor_frame_rect_to_buffer(
            &document,
            &mut self.frame_rgba,
            (dirty.x, dirty.y, dirty.width, dirty.height),
        );
        if self.session.render_workspace_allocation_failed() {
            return Err(RpxError::Internal(
                "renderer scratch allocation failed; reduce the visible layer count or frame size"
                    .into(),
            ));
        }
        self.frame_size = [width, height];
        Ok(())
    }

    /// Samples the currently rendered editor frame at a screen-space pixel.
    ///
    /// Coordinates are relative to the rendered canvas viewport, in physical pixels.
    /// Points outside the transformed document canvas return no sample, so the workspace
    /// background can never be picked as a document colour.
    pub fn sample_visible_color(&self, screen_x: f32, screen_y: f32) -> Option<[u8; 4]> {
        if !screen_x.is_finite() || !screen_y.is_finite() || screen_x < 0.0 || screen_y < 0.0 {
            return None;
        }

        let pixel_x = screen_x.floor() as u32;
        let pixel_y = screen_y.floor() as u32;
        let [frame_width, frame_height] = self.frame_size;
        if pixel_x >= frame_width || pixel_y >= frame_height {
            return None;
        }

        let (canvas_x, canvas_y) = self
            .session
            .viewport
            .screen_to_canvas(screen_x + 0.5, screen_y + 0.5);
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let canvas = document.canvas();
        if canvas_x < 0.0
            || canvas_y < 0.0
            || canvas_x >= canvas.width() as f32
            || canvas_y >= canvas.height() as f32
        {
            return None;
        }

        let offset = ((pixel_y as usize * frame_width as usize) + pixel_x as usize) * 4;
        let pixel = self.frame_rgba.get(offset..offset + 4)?;
        Some([pixel[0], pixel[1], pixel[2], pixel[3]])
    }

    /// Returns a transparent, flattened RGBA8 image at the document's native size.
    ///
    /// The export compositor uses a temporary identity viewport, so editor zoom, pan,
    /// rotation and UI workspace backing are never baked into the image.
    pub fn render_flattened_rgba(&mut self) -> Result<(u32, u32, Vec<u8>)> {
        if self.session.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before exporting".into(),
            ));
        }
        if self.has_active_stroke() {
            self.stroke_end()?;
        }

        let document = self.document.clone();
        let document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let canvas = document.canvas();
        let width = canvas.width();
        let height = canvas.height();
        let byte_len = checked_frame_buffer_len(width, height, MAX_FLATTENED_EXPORT_BYTES)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(byte_len).map_err(|error| {
            RpxError::Internal(format!("unable to reserve export pixels: {error}"))
        })?;
        pixels.resize(byte_len, 0);
        self.session.render_canvas_to_buffer(&document, &mut pixels);
        Ok((width, height, pixels))
    }

    /// Writes the flattened document as a straight-alpha PNG through the bounded
    /// streaming encoder. The temporary viewport used by render_flattened_rgba
    /// excludes editor zoom, pan, rotation and UI chrome.
    pub fn export_flattened_png(&mut self, destination: impl AsRef<Path>) -> Result<()> {
        let (width, height, pixels) = self.render_flattened_rgba()?;
        crate::png_export::write_rgba_png_atomic(destination.as_ref(), width, height, &pixels)
            .map_err(|error| RpxError::Io(format!("PNG export failed: {error}")))?;
        Ok(())
    }

    /// Produces a safe Unicode filename stem for a Save As suggestion.
    pub fn suggested_project_file_name(&self) -> String {
        crate::project_paths::safe_project_stem(&self.document_name())
    }

    pub fn frame_rgba(&self) -> &[u8] {
        &self.frame_rgba
    }

    pub fn frame_size(&self) -> [u32; 2] {
        self.frame_size
    }

    /// Returns and clears the accumulated screen-space dirty rectangle.
    pub fn take_dirty_rect(&mut self) -> Option<DirtyRect> {
        self.dirty_rect.take()
    }

    fn mark_dirty_rect(&mut self, rect: DirtyRect) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        self.dirty_rect = Some(match self.dirty_rect {
            Some(current) => current.union(rect),
            None => rect,
        });
    }

    /// Marks the currently allocated presentation frame for a complete redraw.
    /// Before the first frame is rendered, the next size change marks the new frame.
    fn mark_full_frame_dirty(&mut self) {
        let [width, height] = self.frame_size;
        if width > 0 && height > 0 {
            self.mark_dirty_rect(DirtyRect {
                x: 0,
                y: 0,
                width,
                height,
            });
        }
    }

    fn dirty_rect_around_segment(&self, from: (f32, f32), to: (f32, f32)) -> Option<DirtyRect> {
        let [width, height] = self.frame_size;
        if width == 0
            || height == 0
            || !from.0.is_finite()
            || !from.1.is_finite()
            || !to.0.is_finite()
            || !to.1.is_finite()
        {
            return None;
        }

        // Include the full pointer segment: the brush resampler can emit several
        // dabs between widely spaced input events.
        let radius = (self.session.brush.size * self.session.viewport.zoom * 0.5 + 2.0)
            .ceil()
            .clamp(2.0, width.max(height) as f32);
        let left = (from.0.min(to.0) - radius).floor().clamp(0.0, width as f32) as u32;
        let top = (from.1.min(to.1) - radius)
            .floor()
            .clamp(0.0, height as f32) as u32;
        let right = (from.0.max(to.0) + radius + 1.0)
            .ceil()
            .clamp(0.0, width as f32) as u32;
        let bottom = (from.1.max(to.1) + radius + 1.0)
            .ceil()
            .clamp(0.0, height as f32) as u32;

        (right > left && bottom > top).then_some(DirtyRect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    fn mark_stroke_segment(&mut self, from: (f32, f32), to: (f32, f32)) {
        if let Some(rect) = self.dirty_rect_around_segment(from, to) {
            self.mark_dirty_rect(rect);
            self.active_stroke_rect = Some(match self.active_stroke_rect {
                Some(active) => active.union(rect),
                None => rect,
            });
        }
    }

    pub fn stroke_begin(&mut self, x: f32, y: f32, pressure: f32) -> Result<()> {
        self.stroke_begin_with_stylus_input(x, y, pressure, StylusInput::default())
    }

    pub fn stroke_begin_with_stylus_input(
        &mut self,
        x: f32,
        y: f32,
        pressure: f32,
        stylus_input: StylusInput,
    ) -> Result<()> {
        self.stroke_cancel();
        if self.tool != RasterTool::Freehand && !self.brush_settings().eraser {
            if !x.is_finite() || !y.is_finite() {
                return Err(RpxError::InvalidArgument("Invalid tool position".into()));
            }
            self.tool_start = Some((x, y));
            self.last_pointer = self.tool_start;
            return Ok(());
        }
        self.last_pointer = Some((x, y));
        self.active_stroke_rect = None;
        self.mark_stroke_segment((x, y), (x, y));
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = self.session.stroke_begin_with_stylus_input(
            &mut document,
            x,
            y,
            pressure,
            stylus_input,
        );
        drop(document);
        if result.is_err() {
            self.last_pointer = None;
            self.active_stroke_rect = None;
        }
        result
    }

    pub fn stroke_move(&mut self, x: f32, y: f32, pressure: f32) -> Result<()> {
        self.stroke_move_with_stylus_input(x, y, pressure, StylusInput::default())
    }

    pub fn stroke_move_with_stylus_input(
        &mut self,
        x: f32,
        y: f32,
        pressure: f32,
        stylus_input: StylusInput,
    ) -> Result<()> {
        if self.tool_start.is_some() {
            if !x.is_finite() || !y.is_finite() {
                self.stroke_cancel();
                return Err(RpxError::InvalidArgument("Invalid tool position".into()));
            }
            self.last_pointer = Some((x, y));
            return Ok(());
        }
        let previous = self.last_pointer.unwrap_or((x, y));
        self.mark_stroke_segment(previous, (x, y));
        self.last_pointer = Some((x, y));
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result =
            self.session
                .stroke_move_with_stylus_input(&mut document, x, y, pressure, stylus_input);
        drop(document);
        if result.is_err() {
            if let Some(rect) = self.active_stroke_rect.take() {
                self.mark_dirty_rect(rect);
            }
            self.last_pointer = None;
        }
        result
    }

    pub fn stroke_end(&mut self) -> Result<()> {
        if let Some(start) = self.tool_start.take() {
            let end = self.last_pointer.take().unwrap_or(start);
            return self.finish_tool(start, end);
        }
        let had_active_stroke = self.last_pointer.is_some();
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = self.session.stroke_end(&mut document);
        drop(document);
        if let Some(rect) = self.active_stroke_rect.take() {
            self.mark_dirty_rect(rect);
        }
        self.last_pointer = None;
        if result.is_ok() && had_active_stroke {
            self.mark_document_dirty(self.document_handle);
        }
        result
    }

    /// Cancels any active stroke and applies a two-or-more-touch camera gesture.
    /// Gesture deltas and pivot are expressed in physical screen pixels.
    pub fn apply_viewport_gesture(
        &mut self,
        pan_x: f32,
        pan_y: f32,
        zoom_factor: f32,
        rotation_radians: f32,
        pivot_x: f32,
        pivot_y: f32,
    ) {
        self.stroke_cancel();
        self.session.viewport.apply_pan(pan_x, pan_y);
        self.session
            .viewport
            .apply_zoom(zoom_factor, pivot_x, pivot_y);
        self.session
            .viewport
            .apply_rotation_at(rotation_radians.to_degrees(), pivot_x, pivot_y);
        self.active_stroke_rect = None;
        self.mark_full_frame_dirty();
    }

    /// Snap the completed multi-touch gesture to the nearest quarter turn.
    /// Kept separate from the per-frame gesture path to preserve free rotation.
    pub fn snap_viewport_rotation(&mut self, pivot_x: f32, pivot_y: f32) -> bool {
        const SNAP_STEP_DEG: f32 = 90.0;
        const SNAP_THRESHOLD_DEG: f32 = 3.0;
        let current = self.session.viewport.rotation_deg.rem_euclid(360.0);
        let target = ((current / SNAP_STEP_DEG).round() * SNAP_STEP_DEG).rem_euclid(360.0);
        let correction = (target - current + 540.0).rem_euclid(360.0) - 180.0;
        if correction.abs() > SNAP_THRESHOLD_DEG {
            return false;
        }

        self.session
            .viewport
            .apply_rotation_at(correction, pivot_x, pivot_y);
        self.mark_full_frame_dirty();
        true
    }

    pub fn stroke_cancel(&mut self) {
        self.tool_start = None;
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.stroke_cancel(&mut document);
        drop(document);
        if let Some(rect) = self.active_stroke_rect.take() {
            self.mark_dirty_rect(rect);
        }
        self.last_pointer = None;
    }

    /// True while the pointer that began a stroke has not yet ended or cancelled it.
    pub fn has_active_stroke(&self) -> bool {
        self.last_pointer.is_some()
    }

    /// Whether Undo can change the editor state right now.
    ///
    /// A live stroke is undoable because Undo first cancels its preview. An image
    /// import preview is a separate transient transaction and blocks history actions.
    pub fn can_undo(&self) -> bool {
        !self.session.has_image_import_preview()
            && (self.has_active_stroke() || self.session.history.can_undo())
    }

    /// Whether a committed action is available on the Redo stack.
    pub fn can_redo(&self) -> bool {
        !self.session.has_image_import_preview() && self.session.history.can_redo()
    }

    pub fn undo(&mut self) -> bool {
        if self.has_active_stroke() {
            self.stroke_cancel();
            return true;
        }
        self.mark_full_frame_dirty();
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let changed = self.session.undo(&mut document);
        drop(document);
        if changed {
            self.mark_document_dirty(self.document_handle);
        }
        changed
    }

    pub fn redo(&mut self) -> bool {
        self.mark_full_frame_dirty();
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let changed = self.session.redo(&mut document);
        drop(document);
        if changed {
            self.mark_document_dirty(self.document_handle);
        }
        changed
    }

    /// Changes after committed edits, undo/redo or a document switch.
    pub fn layer_preview_key(&self) -> (u64, u64) {
        (self.document_handle.raw(), self.layer_preview_epoch)
    }

    /// Fixed-size, premultiplied RGBA preview of one layer, not the composite.
    /// Sample at most four pixels per output pixel, independently of canvas size.
    pub fn layer_thumbnail_rgba(&self, id: u64) -> Option<Vec<u8>> {
        let document = self
            .document
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let store = document.layer_store(LayerId(id))?;
        let canvas = document.canvas();
        let edge = LAYER_PREVIEW_EDGE;
        let width = canvas.width() as f32;
        let height = canvas.height() as f32;
        let scale = edge as f32 / width.max(height);
        let fitted_width = (width * scale).round().max(1.0) as usize;
        let fitted_height = (height * scale).round().max(1.0) as usize;
        let left = (edge - fitted_width) / 2;
        let top = (edge - fitted_height) / 2;
        let mut result = vec![0u8; edge * edge * 4];
        if store.is_empty() {
            return Some(result);
        }
        for y in 0..fitted_height {
            for x in 0..fitted_width {
                let mut sum = [0u16; 4];
                for dy in [0.25, 0.75] {
                    for dx in [0.25, 0.75] {
                        let px = (((x as f32 + dx) * width / fitted_width as f32) as u32)
                            .min(canvas.width() - 1);
                        let py = (((y as f32 + dy) * height / fitted_height as f32) as u32)
                            .min(canvas.height() - 1);
                        for (total, value) in sum.iter_mut().zip(store.pixel(px, py)) {
                            *total += u16::from(value);
                        }
                    }
                }
                let offset = ((top + y) * edge + left + x) * 4;
                for (out, sum) in result[offset..offset + 4].iter_mut().zip(sum) {
                    *out = ((sum + 2) / 4) as u8;
                }
            }
        }
        Some(result)
    }

    pub fn layers(&self) -> Vec<LayerSummary> {
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let active = self.session.active_layer_id();
        document
            .layer_ids()
            .iter()
            .rev()
            .filter_map(|id| {
                document.layer(*id).map(|layer| LayerSummary {
                    id: id.0,
                    name: layer.name.clone(),
                    visible: layer.visible,
                    locked: layer.locked,
                    opacity: layer.opacity,
                    active: active == Some(*id),
                })
            })
            .collect()
    }

    pub fn add_layer(&mut self, name: &str) -> Result<u64> {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = document.add_layer(name)?;
        self.session.add_layer(id);
        self.session.set_active_layer(&document, id)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(id.0)
    }

    /// Duplicates a layer through the drawing session and records an Undo action.
    pub fn duplicate_layer(&mut self, id: u64, name: &str) -> Result<u64> {
        self.stroke_cancel();
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let duplicate = self
            .session
            .duplicate_layer(&mut document, LayerId(id), name)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(duplicate.0)
    }

    /// Merges the selected layer into the layer directly below and records one Undo action.
    pub fn merge_layer_down(&mut self, id: u64) -> Result<u64> {
        if self.session.active_layer_id() != Some(LayerId(id)) {
            return Err(RpxError::InvalidArgument(
                "select the layer before using Merge Down".into(),
            ));
        }
        self.stroke_cancel();
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let merged = self.session.merge_layer_down(&mut document)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(merged.0)
    }

    pub fn remove_layer(&mut self, id: u64) -> Result<()> {
        self.stroke_cancel();
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if document.layer_ids().len() <= 1 {
            return Err(RpxError::InvalidArgument(
                "a document must keep at least one layer".into(),
            ));
        }
        let layer_id = LayerId(id);
        self.session.remove_layer(layer_id);
        document.remove_layer(layer_id)?;
        if self.session.active_layer_id().is_none()
            && let Some(fallback) = document.layer_ids().last().copied()
        {
            self.session.set_active_layer(&document, fallback)?;
        }
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }

    pub fn rename_layer(&mut self, id: u64, name: &str) -> Result<()> {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        document.rename_layer(LayerId(id), name)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }

    pub fn set_active_layer(&mut self, id: u64) -> Result<()> {
        let layer_id = LayerId(id);
        if self.session.active_layer_id() != Some(layer_id) {
            self.stroke_cancel();
        }
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session.set_active_layer(&document, layer_id)
    }

    pub fn set_layer_visible(&mut self, id: u64, visible: bool) -> Result<()> {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        document.set_layer_visible(LayerId(id), visible)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }

    pub fn set_layer_opacity(&mut self, id: u64, opacity: f32) -> Result<()> {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        document.set_layer_opacity(LayerId(id), opacity)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }

    pub fn set_layer_locked(&mut self, id: u64, locked: bool) -> Result<()> {
        let layer_id = LayerId(id);
        if locked && self.session.active_layer_id() == Some(layer_id) {
            self.stroke_cancel();
        }
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.session
            .set_layer_locked(&mut document, layer_id, locked)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }

    pub fn move_layer(&mut self, id: u64, target_index: usize) -> Result<()> {
        let mut document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        document.move_layer(LayerId(id), target_index)?;
        drop(document);
        self.mark_full_frame_dirty();
        self.mark_document_dirty(self.document_handle);
        Ok(())
    }

    pub fn brush_settings(&self) -> BrushSettings {
        let brush = &self.session.brush;
        BrushSettings {
            size: brush.size,
            hardness: brush.hardness,
            opacity: brush.opacity,
            flow: brush.flow,
            color: brush.color,
            tip: brush.tip,
            angle_degrees: brush.angle_degrees,
            pressure_curve: brush.pressure_curve,
            tilt_dynamics: brush.tilt_dynamics,
            eraser: matches!(brush.kind, core_brush::BrushKind::Eraser),
        }
    }

    pub fn set_brush_settings(&mut self, settings: BrushSettings) -> Result<()> {
        if !settings.size.is_finite()
            || !(MIN_BRUSH_SIZE..=MAX_BRUSH_SIZE).contains(&settings.size)
            || !settings.hardness.is_finite()
            || !(0.0..=1.0).contains(&settings.hardness)
            || !settings.opacity.is_finite()
            || !(0.0..=1.0).contains(&settings.opacity)
            || !settings.flow.is_finite()
            || !(0.0..=1.0).contains(&settings.flow)
            || !settings.angle_degrees.is_finite()
            || !(-180.0..=180.0).contains(&settings.angle_degrees)
            || !settings.pressure_curve.is_valid()
            || !settings.tilt_dynamics.is_valid()
        {
            return Err(RpxError::InvalidArgument(
                "brush settings are outside supported ranges".into(),
            ));
        }

        self.stroke_cancel();
        let brush = &mut self.session.brush;
        brush.size = settings.size;
        brush.hardness = settings.hardness;
        brush.opacity = settings.opacity;
        brush.flow = settings.flow;
        brush.color = settings.color;
        brush.tip = settings.tip;
        brush.angle_degrees = settings.angle_degrees;
        brush.pressure_curve = settings.pressure_curve;
        brush.tilt_dynamics = settings.tilt_dynamics;
        brush.kind = if settings.eraser {
            core_brush::BrushKind::Eraser
        } else {
            core_brush::BrushKind::Round
        };
        Ok(())
    }

    /// Five curated profiles: Soft, Balanced, Crisp, Sketch and Wash.
    pub fn apply_brush_profile(&mut self, profile: usize) -> Result<()> {
        // Match the legacy BrushPresetLibrary: presets tune hardness, flow and
        // opacity without unexpectedly changing the user's selected brush size.
        let (hardness, flow, opacity) = match profile {
            0 => (0.24, 0.48, 0.86),
            1 => (0.76, 0.88, 1.00),
            2 => (1.00, 1.00, 1.00),
            3 => (0.84, 0.38, 0.88),
            4 => (0.34, 0.52, 0.48),
            _ => {
                return Err(RpxError::InvalidArgument("unknown brush profile".into()));
            }
        };
        let mut settings = self.brush_settings();
        settings.hardness = hardness;
        settings.opacity = opacity;
        settings.flow = flow;
        settings.eraser = false;
        self.set_brush_settings(settings)
    }

    pub fn set_eraser_enabled(&mut self, enabled: bool) {
        self.stroke_cancel();
        self.session.brush.kind = if enabled {
            core_brush::BrushKind::Eraser
        } else {
            core_brush::BrushKind::Round
        };
    }

    pub fn active_document_handle(&self) -> Handle {
        self.document_handle
    }

    /// Saves the active document as an atomic, validated RPX project.
    ///
    /// A live brush stroke is finalized first. A temporary image-import preview
    /// must be explicitly applied or cancelled so it cannot disappear from a save.
    pub fn save_active_document_rpx(&mut self, destination: impl AsRef<Path>) -> Result<()> {
        if self.session.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before saving".into(),
            ));
        }
        if self.has_active_stroke() {
            self.stroke_end()?;
        }
        self.engine.save_rpx(self.document_handle, destination)?;
        self.save_persistent_document(self.document_handle)
    }

    /// Opens an RPX file into the shared Engine and makes it the active document.
    ///
    /// The candidate is fully parsed and budget-checked before registration.
    /// If creating its editor session fails, the candidate is closed and the
    /// previously active document/session remain selected.
    pub fn open_document_rpx(&mut self, source: impl AsRef<Path>) -> Result<Handle> {
        if self.session.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before opening a project".into(),
            ));
        }
        if self.has_active_stroke() {
            self.stroke_end()?;
        }

        let handle = self.engine.open_rpx(source)?;
        let document = match self.engine.document(handle) {
            Ok(document) => document,
            Err(error) => {
                let _ = self.engine.close_document(handle);
                return Err(error);
            }
        };
        let session = {
            let document_guard = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match make_session(&document_guard) {
                Ok(session) => session,
                Err(error) => {
                    drop(document_guard);
                    let _ = self.engine.close_document(handle);
                    return Err(error);
                }
            }
        };

        if let Err(error) = self.register_new_storage(handle) {
            let _ = self.engine.close_document(handle);
            return Err(error);
        }
        if let Err(error) = self.save_persistent_document(handle) {
            self.storage.remove(&handle);
            let _ = self.engine.close_document(handle);
            return Err(error);
        }

        let previous_session = std::mem::replace(&mut self.session, session);
        self.sessions.insert(self.document_handle, previous_session);
        self.document_handle = handle;
        self.document = document;
        self.reset_presentation();
        Ok(handle)
    }

    /// Lists all open durable documents. Thumbnail pixels are generated separately
    /// so the gallery can request them only for visible cards.
    pub fn documents(&self) -> Result<Vec<DocumentSummary>> {
        let mut summaries = Vec::new();
        for handle in self.engine.open_documents() {
            let document = self.engine.document(handle)?;
            let document = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let canvas = document.canvas();
            let storage = self.storage.get(&handle);
            summaries.push(DocumentSummary {
                handle,
                name: document.name().to_owned(),
                width: canvas.width(),
                height: canvas.height(),
                layer_count: document.layer_ids().len(),
                active: handle == self.document_handle,
                saved: storage.is_some_and(|record| record.project_path.is_file()),
                recovered: storage.is_some_and(|record| record.recovered),
            });
        }
        Ok(summaries)
    }

    /// Creates a new in-memory document and makes it the active editor document.
    pub fn create_document(&mut self, name: &str, width: u32, height: u32) -> Result<Handle> {
        let canvas = CanvasSize::new(width, height)?;
        if self.session.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before creating a document".into(),
            ));
        }
        if self.has_active_stroke() {
            self.stroke_end()?;
        }

        let handle = self
            .engine
            .create_document(name, DocumentMode::Raster, canvas)?;
        let layer_id = match self.engine.add_layer(handle, "Layer 1".to_owned()) {
            Ok(id) => id,
            Err(error) => {
                let _ = self.engine.close_document(handle);
                return Err(error);
            }
        };
        let document = match self.engine.document(handle) {
            Ok(document) => document,
            Err(error) => {
                let _ = self.engine.close_document(handle);
                return Err(error);
            }
        };
        let mut session = new_shared_raster_drawing_session(width, height);
        session.add_layer(LayerId(layer_id));
        {
            let document_guard = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Err(error) = session.set_active_layer(&document_guard, LayerId(layer_id)) {
                let _ = self.engine.close_document(handle);
                return Err(error);
            }
        }

        if let Err(error) = self.register_new_storage(handle) {
            let _ = self.engine.close_document(handle);
            return Err(error);
        }
        if let Err(error) = self.save_persistent_document(handle) {
            self.storage.remove(&handle);
            let _ = self.engine.close_document(handle);
            return Err(error);
        }

        let previous_session = std::mem::replace(&mut self.session, session);
        self.sessions.insert(self.document_handle, previous_session);
        self.document_handle = handle;
        self.document = document;
        self.reset_presentation();
        Ok(handle)
    }

    /// Switches to an open document while retaining its independent Undo/Redo session.
    pub fn select_document(&mut self, handle: Handle) -> Result<()> {
        if handle == self.document_handle {
            return Ok(());
        }
        if self.session.has_image_import_preview() {
            return Err(RpxError::InvalidArgument(
                "apply or cancel the image-import preview before switching documents".into(),
            ));
        }
        if self.has_active_stroke() {
            self.stroke_end()?;
        }
        let document = self.engine.document(handle)?;
        let session = if let Some(session) = self.sessions.remove(&handle) {
            session
        } else {
            let document_guard = document
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            make_session(&document_guard)?
        };

        let previous_session = std::mem::replace(&mut self.session, session);
        self.sessions.insert(self.document_handle, previous_session);
        self.document_handle = handle;
        self.document = document;
        self.reset_presentation();
        Ok(())
    }

    /// Closes an in-memory document. At least one document remains open so the
    /// editor always has a valid active document if the user returns from the gallery.
    pub fn close_document(&mut self, handle: Handle) -> Result<()> {
        let open = self.engine.open_documents();
        if !open.contains(&handle) {
            return Err(RpxError::InvalidHandle(handle.raw()));
        }
        if handle == self.document_handle {
            if self.session.has_image_import_preview() {
                return Err(RpxError::InvalidArgument(
                    "apply or cancel the image-import preview before closing the document".into(),
                ));
            }
            if self.has_active_stroke() {
                self.stroke_end()?;
            }
        }

        // Finalize any active stroke before writing the recovery snapshot. A
        // committed stroke marks the document dirty; only then is the snapshot
        // flushed. Writing the snapshot first would persist the pre-stroke image.
        if self.dirty_since.contains_key(&handle) {
            self.autosave_document(handle)?;
        }

        if open.len() == 1 && handle == self.document_handle {
            let canvas = {
                let document = self
                    .document
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                document.canvas()
            };
            self.create_document("Untitled", canvas.width(), canvas.height())?;
        } else if handle == self.document_handle {
            let next = open
                .into_iter()
                .find(|candidate| *candidate != handle)
                .ok_or(RpxError::InvalidHandle(handle.raw()))?;
            self.select_document(next)?;
        }

        self.sessions.remove(&handle);
        self.dirty_since.remove(&handle);
        self.storage.remove(&handle);
        self.engine.close_document(handle)
    }

    /// Renders a bounded thumbnail for a gallery card. The caller should invoke
    /// this only for visible rows; inactive documents reuse their retained session.
    pub fn thumbnail_rgba(&mut self, handle: Handle, width: u32, height: u32) -> Result<Vec<u8>> {
        let byte_len = checked_frame_buffer_len(width, height, MAX_THUMBNAIL_BYTES)?;
        let document = self.engine.document(handle)?;
        let document = document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(byte_len).map_err(|error| {
            RpxError::Internal(format!("unable to reserve gallery thumbnail: {error}"))
        })?;
        pixels.resize(byte_len, 0);

        if handle == self.document_handle {
            self.session
                .render_thumbnail_to_buffer(&document, width, height, &mut pixels);
        } else if let Some(session) = self.sessions.get_mut(&handle) {
            session.render_thumbnail_to_buffer(&document, width, height, &mut pixels);
        } else {
            let mut session = make_session(&document)?;
            session.render_thumbnail_to_buffer(&document, width, height, &mut pixels);
        }
        Ok(pixels)
    }

    fn reset_presentation(&mut self) {
        self.tool_start = None;
        self.tool = RasterTool::Freehand;
        self.frame_rgba.clear();
        self.frame_size = [0, 0];
        self.dirty_rect = None;
        self.active_stroke_rect = None;
        self.last_pointer = None;
    }

    /// Retained capacity of the reusable CPU presentation frame buffer.
    pub fn presentation_buffer_bytes(&self) -> usize {
        self.frame_rgba.capacity()
    }

    pub fn memory_usage(&self) -> MemoryUsage {
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut usage = self.session.memory_usage(&document);
        usage.history_snapshot_bytes = core_session::history_memory_usage_bytes();
        usage
    }

    /// Current editor zoom used by both pinch gestures and the toolbar control.
    pub fn viewport_zoom(&self) -> f32 {
        self.session.viewport.zoom
    }

    /// Sets an absolute zoom while keeping the canvas point at the viewport centre stationary.
    /// The value is clamped to the same limits as Viewport::apply_zoom.
    pub fn set_viewport_zoom(&mut self, zoom: f32) {
        if !zoom.is_finite()
            || !self.session.viewport.zoom.is_finite()
            || self.session.viewport.zoom <= 0.0
        {
            return;
        }

        let target_zoom = zoom.clamp(1.0 / 1024.0, 64.0);
        let factor = target_zoom / self.session.viewport.zoom;
        if (factor - 1.0).abs() <= f32::EPSILON {
            return;
        }

        // A camera change invalidates the active stroke's screen-to-canvas mapping.
        self.stroke_cancel();
        let pivot_x = self.session.viewport.screen_w as f32 * 0.5;
        let pivot_y = self.session.viewport.screen_h as f32 * 0.5;
        self.session.viewport.apply_zoom(factor, pivot_x, pivot_y);
        self.active_stroke_rect = None;
        self.mark_full_frame_dirty();
    }

    pub fn document_name(&self) -> String {
        let document = self
            .document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        document.name().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_work_dir(label: &str) -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("dzp-runtime-{label}-{stamp}"))
    }

    #[test]
    fn presentation_buffer_budget_accepts_the_limit_and_rejects_larger_frames() {
        let budget = MAX_EDITOR_FRAME_BYTES;
        assert_eq!(checked_frame_buffer_len(4096, 4096, budget), Ok(budget));

        let error = checked_frame_buffer_len(4097, 4096, budget).unwrap_err();
        assert_eq!(
            error,
            RpxError::ResourceLimit {
                requested_bytes: 4097 * 4096 * 4,
                budget_bytes: budget,
            }
        );
    }

    #[test]
    fn oversized_frame_is_rejected_before_buffer_allocation_or_dirty_marking() {
        let work_dir = temp_work_dir("frame-budget");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();

        let error = runtime.render_frame(8192, 8192).unwrap_err();
        assert_eq!(
            error,
            RpxError::ResourceLimit {
                requested_bytes: 8192 * 8192 * 4,
                budget_bytes: MAX_EDITOR_FRAME_BYTES,
            }
        );
        assert!(runtime.frame_rgba().is_empty());
        assert_eq!(runtime.frame_size(), [0, 0]);
        assert_eq!(runtime.take_dirty_rect(), None);

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn clean_same_size_frame_is_not_marked_dirty_again() {
        let work_dir = temp_work_dir("idle-frame");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(80, 60).unwrap();
        assert!(runtime.take_dirty_rect().is_some());

        let before = runtime.frame_rgba().to_vec();
        runtime.render_frame(80, 60).unwrap();

        assert_eq!(runtime.frame_rgba(), before.as_slice());
        assert_eq!(runtime.take_dirty_rect(), None);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn ending_or_cancelling_a_live_stroke_keeps_its_dirty_region() {
        let work_dir = temp_work_dir("stroke-finish-dirty");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        runtime.take_dirty_rect();

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        let preview = runtime.take_dirty_rect().unwrap();
        runtime.stroke_end().unwrap();
        assert_eq!(runtime.take_dirty_rect(), Some(preview));

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        let preview = runtime.take_dirty_rect().unwrap();
        runtime.stroke_cancel();
        assert_eq!(runtime.take_dirty_rect(), Some(preview));

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn pinch_cancels_shapes_and_fit_restores_initial_view_without_painting() {
        let dir = temp_work_dir("shape-pinch");
        let mut runtime = EditorRuntime::with_canvas_size(&dir, 256, 128).unwrap();
        runtime.render_frame(320, 480).unwrap();
        let initial = runtime.session.viewport.clone();
        runtime.select_raster_tool(RasterTool::Rectangle);
        runtime.stroke_begin(90.0, 200.0, 1.0).unwrap();
        runtime.stroke_move(130.0, 250.0, 1.0).unwrap();
        runtime.apply_viewport_gesture(23.0, 10.0, 1.5, 0.6, 100.0, 100.0);
        assert!(runtime.shape_preview().is_none());
        runtime.stroke_end().unwrap();
        runtime.fit_view();
        let view = &runtime.session.viewport;
        assert_eq!(view.rotation_deg, 0.0);
        assert_eq!(view.zoom, initial.zoom);
        assert_eq!((view.pan_x, view.pan_y), (initial.pan_x, initial.pan_y));
        assert!(!runtime.can_undo());
        drop(runtime);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn raster_tools_preview_cancel_and_commit_as_one_edit() {
        for tool in [
            RasterTool::Line,
            RasterTool::Rectangle,
            RasterTool::Ellipse,
            RasterTool::Fill,
        ] {
            let dir = temp_work_dir(tool.label());
            let mut runtime = EditorRuntime::with_canvas_size(&dir, 128, 128).unwrap();
            runtime.render_frame(128, 128).unwrap();
            runtime.select_raster_tool(tool);
            runtime.stroke_begin(30.0, 30.0, 1.0).unwrap();
            runtime.stroke_move(90.0, 90.0, 1.0).unwrap();
            assert_eq!(runtime.shape_preview().is_some(), tool != RasterTool::Fill);
            assert!(runtime.undo());
            assert!(!runtime.has_active_stroke());
            assert!(!runtime.can_undo());
            runtime.stroke_begin(30.0, 30.0, 1.0).unwrap();
            if tool != RasterTool::Fill {
                runtime.stroke_move(90.0, 90.0, 1.0).unwrap();
            }
            runtime.stroke_end().unwrap();
            assert!(runtime.undo());
            assert!(!runtime.can_undo());
            assert!(runtime.redo());
            drop(runtime);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn active_stroke_state_tracks_begin_end_and_cancel() {
        let work_dir = temp_work_dir("active-state");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        assert!(!runtime.has_active_stroke());

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        assert!(runtime.has_active_stroke());
        runtime.stroke_cancel();
        assert!(!runtime.has_active_stroke());

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        assert!(runtime.has_active_stroke());
        runtime.stroke_end().unwrap();
        assert!(!runtime.has_active_stroke());

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn toolbar_history_availability_tracks_active_strokes_and_redo_state() {
        let work_dir = temp_work_dir("history-availability");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();

        assert!(!runtime.can_undo());
        assert!(!runtime.can_redo());

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        assert!(runtime.can_undo(), "Undo cancels an unfinished preview");
        assert!(!runtime.can_redo());
        runtime.stroke_end().unwrap();

        assert!(runtime.can_undo());
        assert!(!runtime.can_redo());
        assert!(runtime.undo());
        assert!(!runtime.can_undo());
        assert!(runtime.can_redo());

        assert!(runtime.redo());
        assert!(runtime.can_undo());
        assert!(!runtime.can_redo());

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn gallery_runtime_switches_documents_and_preserves_undo_history() {
        let work_dir = temp_work_dir("gallery-documents");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        let first = runtime.active_document_handle();

        runtime.render_frame(128, 128).unwrap();
        runtime.take_dirty_rect();
        runtime.stroke_begin(48.0, 48.0, 1.0).unwrap();
        runtime.stroke_move(80.0, 80.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();

        let second = runtime.create_document("Second", 256, 128).unwrap();
        assert_eq!(runtime.active_document_handle(), second);
        assert_eq!(runtime.document_name(), "Second");
        let documents = runtime.documents().unwrap();
        assert_eq!(documents.len(), 2);
        assert!(
            documents
                .iter()
                .any(|document| document.handle == first && !document.active)
        );
        assert!(
            documents
                .iter()
                .any(|document| document.handle == second && document.active)
        );

        runtime.select_document(first).unwrap();
        assert_eq!(runtime.document_name(), "Untitled");
        assert!(
            runtime.undo(),
            "the first document keeps its independent history"
        );
        runtime.select_document(second).unwrap();
        assert_eq!(runtime.document_name(), "Second");

        let thumbnail = runtime.thumbnail_rgba(first, 64, 64).unwrap();
        assert_eq!(thumbnail.len(), 64 * 64 * 4);
        assert!(runtime.thumbnail_rgba(first, 8192, 8192).is_err());

        runtime.close_document(first).unwrap();
        assert_eq!(runtime.documents().unwrap().len(), 1);
        assert_eq!(runtime.active_document_handle(), second);

        runtime.close_document(second).unwrap();
        let remaining = runtime.documents().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_ne!(remaining[0].handle, second);
        assert!(remaining[0].active);

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn creating_a_document_finalizes_and_autosaves_the_previous_live_stroke() {
        let work_dir = temp_work_dir("create-finalizes-stroke");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let original = runtime.active_document_handle();
        let blank = runtime.thumbnail_rgba(original, 64, 48).unwrap();

        runtime.stroke_begin(24.0, 32.0, 1.0).unwrap();
        runtime.stroke_move(52.0, 40.0, 0.8).unwrap();
        let next = runtime.create_document("Next", 64, 64).unwrap();

        assert_eq!(runtime.active_document_handle(), next);
        assert!(!runtime.has_active_stroke());
        assert!(runtime.dirty_since.contains_key(&original));

        let storage = runtime.storage.get(&original).unwrap().clone();
        runtime
            .dirty_since
            .insert(original, Instant::now() - AUTOSAVE_DEBOUNCE);
        assert!(runtime.autosave_if_due().unwrap());
        assert!(storage.autosave_path.is_file());
        drop(runtime);

        let mut recovered = EditorRuntime::new(&work_dir).unwrap();
        let summary = recovered
            .documents()
            .unwrap()
            .into_iter()
            .find(|item| item.name == "Untitled" && item.width == 128)
            .expect("the previous document should survive the transition");
        assert!(summary.recovered);
        let actual = recovered.thumbnail_rgba(summary.handle, 64, 48).unwrap();
        assert_ne!(
            actual, blank,
            "the committed stroke must be in the recovery image"
        );

        drop(recovered);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn closing_a_document_flushes_its_final_live_stroke_before_switching_away() {
        let work_dir = temp_work_dir("close-finalizes-stroke");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let closing = runtime.active_document_handle();
        let blank = runtime.thumbnail_rgba(closing, 64, 48).unwrap();

        runtime.create_document("Keep open", 64, 64).unwrap();
        runtime.select_document(closing).unwrap();
        runtime.stroke_begin(24.0, 32.0, 1.0).unwrap();
        runtime.stroke_move(52.0, 40.0, 0.8).unwrap();

        let storage = runtime.storage.get(&closing).unwrap().clone();
        runtime.close_document(closing).unwrap();
        assert!(storage.autosave_path.is_file());
        assert!(!runtime.has_active_stroke());
        drop(runtime);

        let mut recovered = EditorRuntime::new(&work_dir).unwrap();
        let summary = recovered
            .documents()
            .unwrap()
            .into_iter()
            .find(|item| item.name == "Untitled" && item.width == 128)
            .expect("the closed document should remain recoverable");
        assert!(summary.recovered);
        let actual = recovered.thumbnail_rgba(summary.handle, 64, 48).unwrap();
        assert_ne!(
            actual, blank,
            "the final stroke must be in the recovery image"
        );

        drop(recovered);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn corrupt_newer_autosave_falls_back_to_saved_project_without_recovery_badge() {
        let work_dir = temp_work_dir("corrupt-autosave-fallback");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let handle = runtime.active_document_handle();

        runtime.stroke_begin(24.0, 32.0, 1.0).unwrap();
        runtime.stroke_move(52.0, 40.0, 0.8).unwrap();
        runtime.stroke_end().unwrap();
        let expected = runtime.thumbnail_rgba(handle, 64, 48).unwrap();
        runtime.save_persistent_document(handle).unwrap();

        let storage = runtime.storage.get(&handle).unwrap().clone();
        let mut newer_autosave = false;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(10));
            std::fs::write(&storage.autosave_path, b"not a valid RPX archive").unwrap();
            let project_time = std::fs::metadata(&storage.project_path)
                .unwrap()
                .modified()
                .unwrap();
            let autosave_time = std::fs::metadata(&storage.autosave_path)
                .unwrap()
                .modified()
                .unwrap();
            if autosave_time > project_time {
                newer_autosave = true;
                break;
            }
        }
        assert!(
            newer_autosave,
            "test filesystem must expose a newer autosave modification time"
        );
        drop(runtime);

        let mut restored = EditorRuntime::new(&work_dir).unwrap();
        let documents = restored.documents().unwrap();
        assert_eq!(documents.len(), 1);
        assert!(
            !documents[0].recovered,
            "falling back to the canonical project is not a recovery"
        );
        assert!(restored.startup_warning().is_some());
        assert!(!storage.autosave_path.exists());

        let actual = restored
            .thumbnail_rgba(documents[0].handle, 64, 48)
            .unwrap();
        assert_eq!(actual, expected);

        drop(restored);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn runtime_replays_committed_wal_after_restart_before_autosave_debounce() {
        let work_dir = temp_work_dir("wal-crash-recovery");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let original_handle = runtime.active_document_handle();
        let storage = runtime.storage.get(&original_handle).unwrap().clone();

        runtime.stroke_begin(24.0, 32.0, 1.0).unwrap();
        runtime.stroke_move(52.0, 40.0, 0.8).unwrap();
        runtime.stroke_end().unwrap();

        // The append-only transaction is synced before the two-second full
        // autosave debounce expires. Simulate process death at this boundary.
        assert!(storage.journal_path.is_file());
        assert!(std::fs::metadata(&storage.journal_path).unwrap().len() > 36);
        assert!(!storage.autosave_path.exists());
        let expected = runtime.thumbnail_rgba(original_handle, 64, 48).unwrap();
        drop(runtime);

        let mut recovered = EditorRuntime::new(&work_dir).unwrap();
        let documents = recovered.documents().unwrap();
        let restored = documents
            .iter()
            .find(|item| item.name == "Untitled")
            .expect("WAL-recovered document should be present after restart");
        assert_eq!((restored.width, restored.height), (128, 96));
        assert_eq!(restored.layer_count, 1);
        assert!(restored.recovered);
        let actual = recovered.thumbnail_rgba(restored.handle, 64, 48).unwrap();
        assert_eq!(actual, expected);

        drop(recovered);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn newest_valid_autosave_wins_when_journal_rebase_is_interrupted() {
        let work_dir = temp_work_dir("newest-autosave-stale-wal");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let handle = runtime.active_document_handle();
        let storage = runtime.storage.get(&handle).unwrap().clone();

        runtime.stroke_begin(12.0, 18.0, 1.0).unwrap();
        runtime.stroke_move(32.0, 26.0, 0.9).unwrap();
        runtime.stroke_end().unwrap();
        // Preserve a valid WAL bound to the original canonical project, before
        // the later edit is incorporated into the autosave checkpoint.
        let stale_project_wal = fs::read(&storage.journal_path).unwrap();

        runtime.stroke_begin(72.0, 58.0, 1.0).unwrap();
        runtime.stroke_move(102.0, 72.0, 0.85).unwrap();
        runtime.stroke_end().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        runtime.autosave_document(handle).unwrap();
        let expected = runtime.thumbnail_rgba(handle, 64, 48).unwrap();

        // Simulate a crash after the RPX autosave has been committed but before
        // its WAL rebase becomes durable: the old journal still matches project.rpx.
        fs::write(&storage.journal_path, stale_project_wal).unwrap();
        assert!(autosave_is_newer(
            &storage.project_path,
            &storage.autosave_path
        ));
        assert!(
            RecoveryJournal::matches_base(&storage.journal_path, &storage.project_path, storage.id)
                .unwrap()
        );

        drop(runtime);
        let mut restored = EditorRuntime::new(&work_dir).unwrap();
        let documents = restored.documents().unwrap();
        assert_eq!(documents.len(), 1);
        assert!(
            documents[0].recovered,
            "the newest autosave checkpoint must win"
        );
        assert!(
            restored.startup_warning().is_some_and(|warning| {
                warning.contains("did not match the newest valid checkpoint")
            }),
            "the stale project-bound WAL should be reported and ignored"
        );
        let actual = restored
            .thumbnail_rgba(documents[0].handle, 64, 48)
            .unwrap();
        assert_eq!(actual, expected, "no committed edit may be lost");

        drop(restored);
        fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn corrupt_wal_falls_back_to_the_last_valid_project_checkpoint() {
        let work_dir = temp_work_dir("wal-corrupt-fallback");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 96, 80).unwrap();
        let handle = runtime.active_document_handle();
        let storage = runtime.storage.get(&handle).unwrap().clone();
        let checkpoint_pixels = runtime.thumbnail_rgba(handle, 64, 48).unwrap();

        runtime.stroke_begin(32.0, 28.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();
        assert!(storage.journal_path.is_file());
        drop(runtime);

        let mut bytes = std::fs::read(&storage.journal_path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x80;
        std::fs::write(&storage.journal_path, bytes).unwrap();

        let mut restored = EditorRuntime::new(&work_dir).unwrap();
        let documents = restored.documents().unwrap();
        assert_eq!(documents.len(), 1);
        assert!(!documents[0].recovered);
        assert!(
            restored
                .startup_warning()
                .is_some_and(|warning| warning.contains("journal") && warning.contains("rejected"))
        );
        let pixels = restored
            .thumbnail_rgba(documents[0].handle, 64, 48)
            .unwrap();
        assert_eq!(pixels, checkpoint_pixels);

        drop(restored);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn runtime_autosaves_committed_strokes_and_recovers_them_after_restart() {
        let work_dir = temp_work_dir("autosave-recovery");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let original_handle = runtime.active_document_handle();

        runtime.stroke_begin(24.0, 32.0, 1.0).unwrap();
        runtime.stroke_move(52.0, 40.0, 0.8).unwrap();
        runtime.stroke_end().unwrap();
        runtime
            .dirty_since
            .insert(original_handle, Instant::now() - AUTOSAVE_DEBOUNCE);
        assert!(runtime.autosave_if_due().unwrap());

        let expected = runtime.thumbnail_rgba(original_handle, 64, 48).unwrap();
        drop(runtime);

        let mut recovered = EditorRuntime::new(&work_dir).unwrap();
        let documents = recovered.documents().unwrap();
        let restored = documents
            .iter()
            .find(|item| item.name == "Untitled")
            .expect("autosaved document should be present after restart");
        assert_eq!((restored.width, restored.height), (128, 96));
        assert_eq!(restored.layer_count, 1);
        assert!(restored.recovered);
        let restored_handle = restored.handle;
        let actual = recovered.thumbnail_rgba(restored_handle, 64, 48).unwrap();
        assert_eq!(actual, expected);

        drop(recovered);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn corrupt_newer_autosave_falls_back_to_project_without_recovered_badge() {
        let work_dir = temp_work_dir("corrupt-autosave-fallback");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 96, 80).unwrap();
        let handle = runtime.active_document_handle();
        let storage = runtime.storage.get(&handle).unwrap().clone();

        runtime.stroke_begin(32.0, 28.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();
        runtime.autosave_document(handle).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        fs::write(&storage.autosave_path, b"not a valid RPX archive").unwrap();
        assert!(autosave_is_newer(
            &storage.project_path,
            &storage.autosave_path
        ));
        drop(runtime);

        let restored = EditorRuntime::new(&work_dir).unwrap();
        let summary = restored
            .documents()
            .unwrap()
            .into_iter()
            .find(|item| item.handle == restored.active_document_handle())
            .expect("the canonical project should be used as fallback");
        assert!(summary.saved);
        assert!(!summary.recovered);
        assert!(
            restored
                .startup_warning()
                .is_some_and(|warning| warning.contains("could not be restored"))
        );
        assert!(!storage.autosave_path.exists());

        drop(restored);
        fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn manual_save_promotes_the_autosave_to_a_project_and_reopens_as_saved() {
        let work_dir = temp_work_dir("manual-save");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 96, 80).unwrap();
        let handle = runtime.active_document_handle();
        let storage = runtime.storage.get(&handle).unwrap().clone();

        runtime.stroke_begin(32.0, 28.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();
        runtime.save_active_document().unwrap();
        assert!(storage.project_path.is_file());
        assert!(!storage.autosave_path.exists());
        drop(runtime);

        let reopened = EditorRuntime::new(&work_dir).unwrap();
        let summary = reopened
            .documents()
            .unwrap()
            .into_iter()
            .find(|item| item.name == "Untitled")
            .expect("saved project should be reopened");
        assert!(summary.saved);
        assert!(!summary.recovered);
        assert_eq!((summary.width, summary.height), (96, 80));
        drop(reopened);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn runtime_rpx_save_and_open_restores_the_document_and_pixels() {
        let work_dir = temp_work_dir("rpx-round-trip");
        let path = work_dir.with_extension("rpx");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();

        runtime.stroke_begin(24.0, 32.0, 1.0).unwrap();
        runtime.stroke_move(48.0, 40.0, 0.8).unwrap();
        // Save finalizes the current stroke before taking the archive snapshot.
        runtime.save_active_document_rpx(&path).unwrap();

        let saved_preview = runtime
            .thumbnail_rgba(runtime.active_document_handle(), 64, 48)
            .unwrap();

        runtime.create_document("Temporary", 64, 64).unwrap();
        let opened = runtime.open_document_rpx(&path).unwrap();
        assert_eq!(runtime.active_document_handle(), opened);
        assert_eq!(runtime.document_name(), "Untitled");
        let summary = runtime
            .documents()
            .unwrap()
            .into_iter()
            .find(|item| item.handle == opened)
            .expect("opened document should be registered");
        assert_eq!((summary.width, summary.height), (128, 96));
        assert_eq!(summary.layer_count, 1);
        let opened_preview = runtime.thumbnail_rgba(opened, 64, 48).unwrap();
        assert_eq!(opened_preview, saved_preview);

        runtime.close_document(opened).unwrap();
        drop(runtime);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir_all(work_dir);
    }

    #[test]
    fn runtime_refuses_to_persist_an_unapplied_image_import_preview() {
        let work_dir = temp_work_dir("rpx-preview-guard");
        let path = work_dir.with_extension("rpx");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 64, 64).unwrap();
        runtime
            .begin_image_import_owned(1, 1, vec![255, 0, 0, 255])
            .unwrap();

        let error = runtime.save_active_document_rpx(&path).unwrap_err();
        assert!(matches!(error, RpxError::InvalidArgument(_)));
        assert!(runtime.image_import_quad_screen().is_ok());
        assert!(!path.exists());

        runtime.cancel_image_import();
        drop(runtime);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir_all(work_dir);
    }

    #[test]
    fn runtime_creates_a_sparse_document_and_renders_the_white_page() {
        let work_dir = temp_work_dir("render");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(80, 60).unwrap();
        let frame = runtime.frame_rgba();
        assert_eq!(frame.len(), 80 * 60 * 4);
        assert_eq!(&frame[0..4], &[128, 128, 128, 255]);
        let center = (30 * 80 + 40) * 4;
        assert_eq!(&frame[center..center + 4], &[255, 255, 255, 255]);
        assert_eq!(runtime.memory_usage().engine_tile_payload_bytes, 0);
        assert_eq!(runtime.document_name(), "Untitled");
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn stroke_dirty_rect_is_bounded_to_the_brush_region() {
        let work_dir = temp_work_dir("dirty");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        assert_eq!(
            runtime.take_dirty_rect(),
            Some(DirtyRect {
                x: 0,
                y: 0,
                width: 128,
                height: 128
            }),
        );

        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        let dirty = runtime.take_dirty_rect().unwrap();
        assert!(dirty.width < 128 && dirty.height < 128);
        assert!(dirty.x <= 64 && dirty.y <= 64);
        assert!(dirty.x + dirty.width > 64);
        assert!(dirty.y + dirty.height > 64);
        runtime.stroke_cancel();
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn long_pointer_segments_cover_interpolated_dabs_and_cancel_restoration() {
        let work_dir = temp_work_dir("long-segment");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        runtime.take_dirty_rect();

        runtime.stroke_begin(8.0, 64.0, 1.0).unwrap();
        runtime.take_dirty_rect();
        runtime.stroke_move(120.0, 64.0, 1.0).unwrap();
        let dirty = runtime.take_dirty_rect().unwrap();
        assert!(dirty.x <= 8);
        assert!(dirty.x + dirty.width > 120);
        assert!(dirty.width > 100);

        runtime.stroke_cancel();
        let restored = runtime.take_dirty_rect().unwrap();
        assert!(restored.x <= 8);
        assert!(restored.x + restored.width > 120);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn second_touch_camera_gesture_cancels_live_stroke_and_marks_full_frame_dirty() {
        let work_dir = temp_work_dir("gesture");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        runtime.take_dirty_rect();
        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        assert!(runtime.has_active_stroke());
        runtime.take_dirty_rect();

        runtime.apply_viewport_gesture(8.0, 4.0, 1.1, 0.05, 64.0, 64.0);
        assert!(!runtime.has_active_stroke());
        runtime.stroke_end().unwrap();
        assert_eq!(
            runtime.take_dirty_rect(),
            Some(DirtyRect {
                x: 0,
                y: 0,
                width: 128,
                height: 128
            }),
        );
        assert_eq!(runtime.memory_usage().engine_tile_payload_bytes, 0);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn layer_runtime_supports_selection_metadata_order_and_safe_removal() {
        let work_dir = temp_work_dir("layers");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();

        let initial = runtime.layers();
        assert_eq!(initial.len(), 1);
        assert!(initial[0].active);

        let ink_id = runtime.add_layer("Ink").unwrap();
        let layers = runtime.layers();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].id, ink_id);
        assert!(layers[0].active);

        runtime.rename_layer(ink_id, "Line art").unwrap();
        runtime.set_layer_visible(ink_id, false).unwrap();
        runtime.set_layer_opacity(ink_id, 0.45).unwrap();
        runtime.set_layer_locked(ink_id, true).unwrap();
        let updated = runtime.layers();
        assert_eq!(updated[0].name, "Line art");
        assert!(!updated[0].visible);
        assert_eq!(updated[0].opacity, 0.45);
        assert!(updated[0].locked);

        let base_id = updated[1].id;
        runtime.move_layer(ink_id, 0).unwrap();
        assert_eq!(runtime.layers()[1].id, ink_id);
        runtime.set_active_layer(base_id).unwrap();
        assert!(
            runtime
                .layers()
                .iter()
                .any(|layer| layer.id == base_id && layer.active)
        );

        runtime.remove_layer(ink_id).unwrap();
        assert_eq!(runtime.layers().len(), 1);
        assert!(runtime.layers()[0].active);
        assert!(
            runtime.remove_layer(base_id).is_err(),
            "the last layer must be preserved"
        );

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn brush_profiles_and_settings_are_validated_and_editable() {
        let work_dir = temp_work_dir("brush");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();

        let mut initial = runtime.brush_settings();
        initial.size = 73.0;
        initial.tilt_dynamics = TiltDynamics {
            enabled: true,
            minimum_minor_axis_ratio: 0.25,
        };
        runtime.set_brush_settings(initial).unwrap();

        let expected = [
            (0.24, 0.48, 0.86),
            (0.76, 0.88, 1.00),
            (1.00, 1.00, 1.00),
            (0.84, 0.38, 0.88),
            (0.34, 0.52, 0.48),
        ];
        for (profile, (hardness, flow, opacity)) in expected.into_iter().enumerate() {
            runtime.apply_brush_profile(profile).unwrap();
            let settings = runtime.brush_settings();
            assert_eq!(
                settings.size, 73.0,
                "preset {profile} must preserve brush size"
            );
            assert_eq!(settings.hardness, hardness);
            assert_eq!(settings.flow, flow);
            assert_eq!(settings.opacity, opacity);
            assert_eq!(settings.tilt_dynamics, initial.tilt_dynamics);
            assert!(!settings.eraser);
        }
        assert!(runtime.apply_brush_profile(5).is_err());

        let mut settings = runtime.brush_settings();
        settings.size = 42.0;
        settings.hardness = 0.5;
        settings.opacity = 0.7;
        settings.flow = 0.3;
        settings.color = [20, 40, 60, 255];
        settings.eraser = true;
        settings.tilt_dynamics = TiltDynamics {
            enabled: true,
            minimum_minor_axis_ratio: 0.3,
        };
        runtime.set_brush_settings(settings).unwrap();
        assert_eq!(runtime.brush_settings(), settings);

        settings.tilt_dynamics.minimum_minor_axis_ratio = 0.1;
        assert!(runtime.set_brush_settings(settings).is_err());
        settings.tilt_dynamics = TiltDynamics::default();

        // Preserve the legacy editor's full 1–1000 px brush-size range.
        settings.size = 1000.0;
        runtime.set_brush_settings(settings).unwrap();
        assert_eq!(runtime.brush_settings().size, 1000.0);
        settings.size = 1000.1;
        assert!(runtime.set_brush_settings(settings).is_err());

        settings.size = 42.0;
        settings.hardness = f32::NAN;
        assert!(runtime.set_brush_settings(settings).is_err());
        runtime.set_eraser_enabled(false);
        assert!(!runtime.brush_settings().eraser);

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn eraser_switch_preserves_complete_brush_recipe() {
        let work_dir = temp_work_dir("eraser-switch");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        let mut brush = runtime.brush_settings();
        brush.tip = BrushTip::Chisel;
        brush.size = 26.0;
        brush.opacity = 0.65;
        brush.hardness = 0.8;
        brush.flow = 0.7;
        brush.color = [220, 20, 40, 255];
        brush.angle_degrees = 45.0;
        brush.tilt_dynamics = TiltDynamics {
            enabled: true,
            minimum_minor_axis_ratio: 0.3,
        };
        brush.eraser = false;
        runtime.set_brush_settings(brush).unwrap();

        let mut eraser = brush;
        eraser.eraser = true;
        for _ in 0..3 {
            runtime.set_eraser_enabled(true);
            assert_eq!(runtime.brush_settings(), eraser);
            runtime.set_eraser_enabled(false);
            assert_eq!(runtime.brush_settings(), brush);
        }

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn layer_preview_is_bounded_transparent_and_tracks_undo() {
        let work_dir = temp_work_dir("layer-preview");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 64).unwrap();
        let layer = runtime.layers()[0].id;
        let initial_key = runtime.layer_preview_key();
        let blank = runtime.layer_thumbnail_rgba(layer).unwrap();
        assert_eq!(blank.len(), LAYER_PREVIEW_EDGE * LAYER_PREVIEW_EDGE * 4);
        assert!(blank.iter().all(|&value| value == 0));
        assert!(runtime.layer_thumbnail_rgba(u64::MAX).is_none());
        runtime.render_frame(128, 64).unwrap();
        runtime.stroke_begin(64.0, 32.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();
        assert_ne!(runtime.layer_preview_key(), initial_key);
        let drawn = runtime.layer_thumbnail_rgba(layer).unwrap();
        assert!(drawn.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0));
        // Letterboxing preserves aspect ratio rather than stretching the layer.
        assert!(
            drawn[..LAYER_PREVIEW_EDGE * 4 * 12]
                .iter()
                .all(|&value| value == 0)
        );
        assert!(runtime.undo());
        assert_eq!(runtime.layer_thumbnail_rgba(layer).unwrap(), blank);
        assert!(runtime.redo());
        let second = runtime.add_layer("Empty").unwrap();
        assert_eq!(runtime.layer_thumbnail_rgba(second).unwrap(), blank);
        assert_eq!(runtime.layer_thumbnail_rgba(layer).unwrap(), drawn);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn switching_away_from_imported_photo_routes_ink_to_middle_layer() {
        let work_dir = temp_work_dir("photo-selection");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        let base = runtime.layers()[0].id;
        let middle = runtime.add_layer("Layer 2").unwrap();
        runtime.set_layer_opacity(middle, 0.9).unwrap();
        runtime
            .begin_image_import_owned(32, 32, vec![255; 32 * 32 * 4])
            .unwrap();
        let photo = runtime.apply_image_import("Photo").unwrap();
        runtime.set_layer_opacity(photo, 0.36).unwrap();
        let snapshot = |rt: &EditorRuntime, id| rt.layer_thumbnail_rgba(id).unwrap();
        let before = snapshot(&runtime, photo);
        let blank = snapshot(&runtime, middle);
        runtime.set_active_layer(middle).unwrap();
        runtime.stroke_begin(64., 64., 1.).unwrap();
        runtime.stroke_end().unwrap();
        runtime.render_frame(128, 128).unwrap();
        assert!(runtime.layers()[1].active);
        assert_eq!(runtime.layers()[1].opacity, 0.9);
        assert_eq!(runtime.layers()[0].opacity, 0.36);
        assert_ne!(snapshot(&runtime, middle), blank);
        assert_eq!(snapshot(&runtime, base), blank);
        assert_eq!(snapshot(&runtime, photo), before);
        assert!(runtime.undo());
        assert_eq!(snapshot(&runtime, middle), blank);
        assert_eq!(snapshot(&runtime, photo), before);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }
    #[test]
    fn direct_session_strokes_and_undo_update_the_same_document() {
        let work_dir = temp_work_dir("stroke");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        runtime.render_frame(128, 128).unwrap();
        runtime.stroke_begin(64.0, 64.0, 1.0).unwrap();
        runtime.stroke_end().unwrap();
        assert!(runtime.memory_usage().engine_tile_payload_bytes > 0);
        assert!(runtime.undo());
        assert!(runtime.memory_usage().history_snapshot_bytes > 0);
        assert!(runtime.redo());
        assert!(runtime.memory_usage().engine_tile_payload_bytes > 0);
        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }
    #[test]
    fn editor_runtime_gallery_documents_share_the_engine_tile_budget() {
        let work_dir = temp_work_dir("gallery-engine-budget");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        let first = runtime.active_document_handle();
        let second = runtime.create_document("Colors", 128, 128).unwrap();

        let first_document = runtime.engine.document(first).unwrap();
        let first_layer = first_document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .layer_ids()[0]
            .0;
        let second_document = runtime.engine.document(second).unwrap();
        let second_layer = second_document
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .layer_ids()[0]
            .0;

        runtime
            .engine
            .set_pixel(first, first_layer, 1, 1, 0xFFFF_0000)
            .unwrap();
        runtime
            .engine
            .set_pixel(second, second_layer, 2, 2, 0xFF00_FF00)
            .unwrap();

        assert_eq!(runtime.documents().unwrap().len(), 2);
        assert_eq!(runtime.engine.tile_memory_budget_bytes(), 512 * 1024 * 1024);
        assert!(runtime.engine.tile_memory_used_bytes() > 0);
        assert!(
            runtime.engine.tile_memory_used_bytes() <= runtime.engine.tile_memory_budget_bytes()
        );

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn editor_runtime_generates_bounded_thumbnails_for_open_documents() {
        let work_dir = temp_work_dir("gallery-thumbnail");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 128).unwrap();
        let handle = runtime.create_document("Thumbnail", 256, 128).unwrap();

        let pixels = runtime.thumbnail_rgba(handle, 96, 48).unwrap();
        assert_eq!(pixels.len(), 96 * 48 * 4);
        assert!(
            pixels
                .as_slice()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
        assert!(runtime.thumbnail_rgba(handle, 8192, 8192).is_err());

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn flattened_export_is_native_resolution_and_independent_of_editor_viewport() {
        let work_dir = temp_work_dir("flattened-export");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 64, 48).unwrap();

        runtime.stroke_begin(16.0, 18.0, 1.0).unwrap();
        runtime.stroke_move(42.0, 24.0, 0.8).unwrap();
        runtime.stroke_end().unwrap();
        let (width, height, expected) = runtime.render_flattened_rgba().unwrap();
        assert_eq!((width, height), (64, 48));
        assert_eq!(expected.len(), 64 * 48 * 4);
        assert!(expected.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0));

        // Editor camera gestures must not change a full-resolution file export.
        runtime.apply_viewport_gesture(37.0, -19.0, 2.4, 43.0, 32.0, 24.0);
        let (after_width, after_height, actual) = runtime.render_flattened_rgba().unwrap();
        assert_eq!((after_width, after_height), (64, 48));
        assert_eq!(actual, expected);

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn closing_a_document_invalidates_its_generational_handle() {
        let work_dir = temp_work_dir("gallery-document-close");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 64, 64).unwrap();
        let handle = runtime.active_document_handle();

        runtime.close_document(handle).unwrap();

        assert!(runtime.engine.document(handle).is_err());
        assert!(runtime.select_document(handle).is_err());
        let remaining = runtime.documents().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_ne!(remaining[0].handle, handle);
        assert!(remaining[0].active);

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn visible_color_sampling_uses_the_rendered_frame_and_rejects_workspace() {
        let work_dir = temp_work_dir("visible-color-sampling");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 64, 48).unwrap();
        runtime.render_frame(64, 48).unwrap();

        assert!(runtime.sample_visible_color(32.0, 24.0).is_some());
        assert!(runtime.sample_visible_color(-1.0, 24.0).is_none());
        assert!(runtime.sample_visible_color(64.0, 24.0).is_none());
        assert!(runtime.sample_visible_color(32.0, 48.0).is_none());
        assert!(runtime.sample_visible_color(f32::NAN, 1.0).is_none());

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn viewport_rotation_snaps_only_after_the_gesture_finishes() {
        let work_dir = temp_work_dir("rotation-snap");
        let mut runtime = EditorRuntime::new(&work_dir).unwrap();
        runtime.create_document("Rotation", 64, 64).unwrap();

        runtime.apply_viewport_gesture(0.0, 0.0, 1.0, 1.0_f32.to_radians(), 32.0, 32.0);
        assert!((runtime.session.viewport.rotation_deg - 1.0).abs() < 0.001);

        runtime.apply_viewport_gesture(0.0, 0.0, 1.0, 87.0_f32.to_radians(), 32.0, 32.0);
        assert!((runtime.session.viewport.rotation_deg - 88.0).abs() < 0.001);
        assert!(runtime.snap_viewport_rotation(32.0, 32.0));
        assert!((runtime.session.viewport.rotation_deg - 90.0).abs() < 0.001);

        runtime.apply_viewport_gesture(0.0, 0.0, 1.0, (-89.0_f32).to_radians(), 32.0, 32.0);
        assert!((runtime.session.viewport.rotation_deg - 1.0).abs() < 0.001);
        assert!(runtime.snap_viewport_rotation(32.0, 32.0));
        assert!(runtime.session.viewport.rotation_deg.abs() < 0.001);

        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn viewport_rotation_does_not_snap_outside_the_cardinal_threshold() {
        let work_dir = temp_work_dir("rotation-no-snap");
        let mut runtime = EditorRuntime::new(&work_dir).unwrap();
        runtime.create_document("Rotation", 64, 64).unwrap();

        runtime.apply_viewport_gesture(0.0, 0.0, 1.0, 85.0_f32.to_radians(), 32.0, 32.0);
        assert!(!runtime.snap_viewport_rotation(32.0, 32.0));
        assert!((runtime.session.viewport.rotation_deg - 85.0).abs() < 0.001);

        std::fs::remove_dir_all(work_dir).unwrap();
    }

    #[test]
    fn zoom_control_sets_absolute_scale_without_shifting_the_centre_anchor() {
        let work_dir = temp_work_dir("zoom-control");
        let mut runtime = EditorRuntime::with_canvas_size(&work_dir, 128, 96).unwrap();
        let pivot_x = runtime.session.viewport.screen_w as f32 * 0.5;
        let pivot_y = runtime.session.viewport.screen_h as f32 * 0.5;
        let before = runtime.session.viewport.screen_to_canvas(pivot_x, pivot_y);
        runtime.stroke_begin(24.0, 24.0, 1.0).unwrap();
        assert!(runtime.has_active_stroke());

        runtime.set_viewport_zoom(2.5);
        assert!(!runtime.has_active_stroke());
        assert!((runtime.viewport_zoom() - 2.5).abs() < 0.001);
        let after = runtime.session.viewport.screen_to_canvas(pivot_x, pivot_y);
        assert!((before.0 - after.0).abs() < 0.001);
        assert!((before.1 - after.1).abs() < 0.001);

        runtime.set_viewport_zoom(1000.0);
        assert_eq!(runtime.viewport_zoom(), 64.0);
        runtime.set_viewport_zoom(f32::NAN);
        assert_eq!(runtime.viewport_zoom(), 64.0);

        drop(runtime);
        std::fs::remove_dir_all(work_dir).unwrap();
    }
}
