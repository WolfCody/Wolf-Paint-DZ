//! Atomic app-private storage for editable vector projects. The standalone DZV
//! extension keeps these files distinct from raster RPX until an RPX container
//! for vector scenes is defined. This module does not expose storage to Android UI.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use core_vector::VectorDocument;
use core_vector::scene_io::{
    MAX_SCENE_BYTES, SCENE_MAGIC, SceneIoError, decode_scene, encode_scene,
};
use core_vector::transform_session::{TransformEditError, VectorTransformSession};

pub const VECTOR_PROJECT_EXTENSION: &str = "dzv";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum VectorProjectError {
    WrongExtension,
    NotRegularFile,
    NotVectorProject,
    TooLarge,
    ChangedWhileReading,
    AllocationFailed,
    StagedFileMismatch,
    Io(io::Error),
    Scene(SceneIoError),
    PendingGesture(TransformEditError),
    SavedButDirectorySyncFailed(io::Error),
}

impl std::fmt::Display for VectorProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongExtension => f.write_str("vector projects must use the .dzv extension"),
            Self::NotRegularFile => f.write_str("vector project path is not a regular file"),
            Self::NotVectorProject => {
                f.write_str("refusing to replace a file without a vector project header")
            }
            Self::TooLarge => f.write_str("vector project exceeds the file-size limit"),
            Self::ChangedWhileReading => f.write_str("vector project changed while reading"),
            Self::AllocationFailed => f.write_str("unable to allocate the vector project buffer"),
            Self::StagedFileMismatch => {
                f.write_str("staged vector project did not match the encoded scene")
            }
            Self::Io(error) => write!(f, "{error}"),
            Self::Scene(error) => write!(f, "{error}"),
            Self::PendingGesture(error) => write!(f, "{error}"),
            Self::SavedButDirectorySyncFailed(error) => {
                write!(
                    f,
                    "vector file was replaced, but directory sync failed: {error}"
                )
            }
        }
    }
}

impl std::error::Error for VectorProjectError {}

impl From<io::Error> for VectorProjectError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<SceneIoError> for VectorProjectError {
    fn from(error: SceneIoError) -> Self {
        Self::Scene(error)
    }
}

type Result<T> = std::result::Result<T, VectorProjectError>;

/// Decode and validate an independent candidate. A failed open does not mutate
/// the caller's current document or history.
pub fn open_vector_project(path: &Path) -> Result<VectorDocument> {
    validate_extension(path)?;
    let mut file = open_regular_file(path)?;
    let file_size = file.metadata()?.len();
    if file_size > MAX_SCENE_BYTES as u64 {
        return Err(VectorProjectError::TooLarge);
    }
    let size = file_size as usize;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| VectorProjectError::AllocationFailed)?;
    bytes.resize(size, 0);
    file.read_exact(&mut bytes)?;
    if file.read(&mut [0u8; 1])? != 0 {
        return Err(VectorProjectError::ChangedWhileReading);
    }
    Ok(decode_scene(&bytes)?)
}

/// Save the committed edit state only. An active transform cannot accidentally
/// become permanent because an autosave happened during a drag.
pub fn save_vector_session(path: &Path, session: &VectorTransformSession) -> Result<()> {
    VectorProjectSnapshot::from_session(session)?.write(path)
}

/// Bounded, encoded state captured from a committed session. The editor can move
/// it to an I/O worker without sharing the live document or its undo history.
pub struct VectorProjectSnapshot(Vec<u8>);

impl VectorProjectSnapshot {
    pub fn from_session(session: &VectorTransformSession) -> Result<Self> {
        let document = session
            .committed_document()
            .map_err(VectorProjectError::PendingGesture)?;
        Ok(Self(encode_scene(document)?))
    }

    pub fn write(self, path: &Path) -> Result<()> {
        write_snapshot(path, &self.0)
    }
}

/// Write to a temporary sibling, sync and verify it, then atomically replace a
/// previous vector project. Failure before the rename leaves the old file intact.
pub fn save_vector_project(path: &Path, document: &VectorDocument) -> Result<()> {
    validate_extension(path)?;
    check_destination(path)?;
    VectorProjectSnapshot(encode_scene(document)?).write(path)
}

fn write_snapshot(path: &Path, bytes: &[u8]) -> Result<()> {
    validate_extension(path)?;
    check_destination(path)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let (mut guard, mut temp) = create_temp(parent)?;
    temp.write_all(bytes)?;
    temp.sync_all()?;
    drop(temp);
    verify_staged(&guard.path, bytes)?;
    // Recheck the destination after encoding and writing. This does not attempt
    // to lock out other processes; the app serializes writes to each private path.
    check_destination(path)?;
    fs::rename(&guard.path, path)?;
    guard.cleanup = false;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(VectorProjectError::SavedButDirectorySyncFailed)?;
    Ok(())
}

fn validate_extension(path: &Path) -> Result<()> {
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(VECTOR_PROJECT_EXTENSION))
    {
        Ok(())
    } else {
        Err(VectorProjectError::WrongExtension)
    }
}

fn open_regular_file(path: &Path) -> Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(VectorProjectError::NotRegularFile);
    }
    Ok(File::open(path)?)
}

fn check_destination(path: &Path) -> Result<()> {
    match open_regular_file(path) {
        Ok(mut file) => {
            let mut header = [0u8; 8];
            match file.read_exact(&mut header) {
                Ok(()) if &header == SCENE_MAGIC => Ok(()),
                Ok(()) => Err(VectorProjectError::NotVectorProject),
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                    Err(VectorProjectError::NotVectorProject)
                }
                Err(error) => Err(error.into()),
            }
        }
        Err(VectorProjectError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

struct TempProject {
    path: PathBuf,
    cleanup: bool,
}
impl Drop for TempProject {
    fn drop(&mut self) {
        if self.cleanup {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn create_temp(parent: &Path) -> Result<(TempProject, File)> {
    for _ in 0..128 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".dzp-vector.{}.{sequence}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                return Ok((
                    TempProject {
                        path,
                        cleanup: true,
                    },
                    file,
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not reserve a vector staging file",
    )
    .into())
}

fn verify_staged(path: &Path, expected: &[u8]) -> Result<()> {
    let mut file = open_regular_file(path)?;
    if file.metadata()?.len() != expected.len() as u64 {
        return Err(VectorProjectError::StagedFileMismatch);
    }
    let mut block = [0u8; 8192];
    for bytes in expected.chunks(block.len()) {
        let output = &mut block[..bytes.len()];
        file.read_exact(output)?;
        if output != bytes {
            return Err(VectorProjectError::StagedFileMismatch);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::CanvasSize;
    use core_vector::{NodeKind, RectGeometry, SelectionTarget, VectorNode};

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let (guard, file) = create_temp(&std::env::temp_dir()).unwrap();
            drop(file);
            let path = guard.path.with_extension("dir");
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scene(name: &str) -> (VectorDocument, SelectionTarget) {
        let mut scene = VectorDocument::new(name, CanvasSize::new(432, 765).unwrap()).unwrap();
        let layer = scene.layers()[0].id();
        let id = scene.allocate_node_id().unwrap();
        let node = VectorNode::new(
            id,
            NodeKind::Rect(RectGeometry {
                x: 1.0,
                y: 2.0,
                width: 10.0,
                height: 20.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        );
        scene.add_node(layer, 0, node).unwrap();
        (scene, SelectionTarget::new(layer, id))
    }

    #[test]
    fn replacement_preserves_editability_and_leaves_no_staging_file() {
        let temp = Directory::new();
        let path = temp.0.join("Canvas.dzv");
        let (first, _) = scene("First");
        let (second, target) = scene("Карандаш");
        save_vector_project(&path, &first).unwrap();
        save_vector_project(&path, &second).unwrap();
        let mut reopened = open_vector_project(&path).unwrap();
        assert_eq!(reopened.name(), "Карандаш");
        assert_eq!(reopened.canvas(), second.canvas());
        assert_eq!(reopened.layers(), second.layers());
        assert!(
            reopened
                .remove_node(target.layer_id(), target.node_id())
                .is_ok()
        );
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    }

    #[test]
    fn refuses_raster_suffix_and_nonvector_destination_without_mutating_bytes() {
        let temp = Directory::new();
        let raster = temp.0.join("Image.rpx");
        let unrecognized = temp.0.join("Not a scene.dzv");
        fs::write(&raster, b"raster-file").unwrap();
        fs::write(&unrecognized, b"other-file").unwrap();
        let (scene, _) = scene("Vector");
        assert!(matches!(
            save_vector_project(&raster, &scene),
            Err(VectorProjectError::WrongExtension)
        ));
        assert!(matches!(
            save_vector_project(&unrecognized, &scene),
            Err(VectorProjectError::NotVectorProject)
        ));
        assert_eq!(fs::read(raster).unwrap(), b"raster-file");
        assert_eq!(fs::read(unrecognized).unwrap(), b"other-file");
    }

    #[test]
    fn active_gesture_is_not_saved_and_then_commit_is_editable_on_reopen() {
        let temp = Directory::new();
        let path = temp.0.join("Gestures.dzv");
        let (scene, target) = scene("Gestures");
        let mut session = VectorTransformSession::new(scene);
        save_vector_session(&path, &session).unwrap();
        let before = fs::read(&path).unwrap();
        session.select(target).unwrap();
        session.begin_transform().unwrap();
        session
            .update_transform(core_vector::AffineTransform::new(
                1.0, 0.0, 0.0, 1.0, 15.0, 0.0,
            ))
            .unwrap();
        assert!(matches!(
            save_vector_session(&path, &session),
            Err(VectorProjectError::PendingGesture(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), before);
        session.commit_transform().unwrap();
        save_vector_session(&path, &session).unwrap();
        let loaded = open_vector_project(&path).unwrap();
        assert_eq!(loaded.layers()[0].nodes()[0].transform().e, 15.0);
    }

    #[test]
    fn refuses_oversize_and_corrupt_payloads_before_returning_document() {
        let temp = Directory::new();
        let path = temp.0.join("Broken.dzv");
        let file = File::create(&path).unwrap();
        file.set_len(MAX_SCENE_BYTES as u64 + 1).unwrap();
        assert!(matches!(
            open_vector_project(&path),
            Err(VectorProjectError::TooLarge)
        ));
        drop(file);
        fs::remove_file(&path).unwrap();
        let (scene, _) = scene("Valid");
        save_vector_project(&path, &scene).unwrap();
        let mut data = fs::read(&path).unwrap();
        *data.last_mut().unwrap() ^= 1;
        fs::write(&path, data).unwrap();
        assert!(matches!(
            open_vector_project(&path),
            Err(VectorProjectError::Scene(SceneIoError::ChecksumMismatch))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_or_replace_a_symlink() {
        let temp = Directory::new();
        let path = temp.0.join("Symlink.dzv");
        let real = temp.0.join("Target.dzv");
        let (scene, _) = scene("Vector");
        save_vector_project(&real, &scene).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        assert!(matches!(
            open_vector_project(&path),
            Err(VectorProjectError::NotRegularFile)
        ));
        assert!(matches!(
            save_vector_project(&path, &scene),
            Err(VectorProjectError::NotRegularFile)
        ));
        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
    }
}
