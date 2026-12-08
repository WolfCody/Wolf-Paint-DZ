//! Versioned, deterministic RPX project archive support.
//!
//! RPX v1 is a ZIP32 archive with stored (uncompressed) entries. Keeping tiles
//! stored makes the reader bounded and prevents decompression bombs; every
//! 256x256 premultiplied RGBA8 tile is protected by ZIP CRC-32 and is charged
//! against the same Engine-wide tile budget as live painting.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use core_raster::{TILE_BYTES, TileCoord, TileMemoryBudget};

use crate::document::{CanvasSize, Document, DocumentMode};
use crate::error::{Result, RpxError};
use crate::raster_layer::LayerId;

pub const RPX_FORMAT_VERSION: u16 = 1;
const MANIFEST_MAGIC: &[u8; 8] = b"WOLFRPX\0";
const MANIFEST_NAME: &str = "manifest.bin";
const MAX_ARCHIVE_BYTES: u64 = 640 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 32 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = u16::MAX as usize - 1;
const MAX_LAYER_COUNT: usize = MAX_ARCHIVE_ENTRIES;
const ZIP_EOCD_SIGNATURE: u32 = 0x0605_4b50;
const ZIP_CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const ZIP_LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const ZIP_EOCD_LEN: usize = 22;
const ZIP_CENTRAL_LEN: usize = 46;
const ZIP_LOCAL_LEN: usize = 30;
const ZIP_UTF8_FLAG: u16 = 1 << 11;

#[derive(Debug)]
struct TileRecord {
    coord: TileCoord,
    crc32: u32,
    size: u32,
}

#[derive(Debug)]
struct LayerRecord {
    id: LayerId,
    name: String,
    visible: bool,
    locked: bool,
    opacity: f32,
    tiles: Vec<TileRecord>,
}

#[derive(Debug)]
struct ProjectManifest {
    name: String,
    canvas: CanvasSize,
    layers: Vec<LayerRecord>,
    total_tiles: usize,
}

#[derive(Debug)]
struct CentralEntry {
    name: String,
    crc32: u32,
    size: u32,
    local_offset: u32,
    data_offset: u64,
}

struct TempFileGuard {
    path: PathBuf,
    committed: bool,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(crate) fn save_document(document: &Document, destination: &Path) -> Result<()> {
    if document.mode() != DocumentMode::Raster {
        return Err(RpxError::Unsupported(
            "RPX v1 currently stores raster documents",
        ));
    }

    let manifest = build_manifest(document)?;
    let manifest_bytes = encode_manifest(&manifest)?;
    let entry_count = manifest
        .total_tiles
        .checked_add(1)
        .ok_or_else(|| RpxError::InvalidArgument("RPX entry count overflow".into()))?;
    if entry_count > MAX_ARCHIVE_ENTRIES {
        return Err(RpxError::ResourceLimit {
            requested_bytes: entry_count,
            budget_bytes: MAX_ARCHIVE_ENTRIES,
        });
    }

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(io_error)?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| RpxError::Internal(format!("system clock is before Unix epoch: {error}")))?
        .as_nanos();
    let file_name = destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let temporary = parent.join(format!(".{file_name}.tmp.{}.{}", std::process::id(), stamp));
    let mut guard = TempFileGuard {
        path: temporary.clone(),
        committed: false,
    };

    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(io_error)?;
        write_archive(&mut file, document, &manifest, &manifest_bytes)?;
        file.flush().map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        drop(file);

        // Re-open and fully validate the completed archive before it can replace
        // the last known-good project file.
        verify_archive(&temporary)?;
        fs::rename(&temporary, destination).map_err(io_error)?;
        if let Ok(directory) = File::open(parent) {
            directory.sync_all().map_err(io_error)?;
        }
        Ok(())
    })();

    if result.is_ok() {
        guard.committed = true;
    }
    result
}

pub(crate) fn load_document(source: &Path, budget: Arc<TileMemoryBudget>) -> Result<Document> {
    let mut file = File::open(source).map_err(io_error)?;
    let file_len = file.metadata().map_err(io_error)?.len();
    if file_len > MAX_ARCHIVE_BYTES {
        return Err(RpxError::ResourceLimit {
            requested_bytes: usize::try_from(file_len).unwrap_or(usize::MAX),
            budget_bytes: usize::try_from(MAX_ARCHIVE_BYTES).unwrap_or(usize::MAX),
        });
    }

    let entries = parse_archive(&mut file, file_len)?;
    let manifest_entry = entries
        .iter()
        .find(|entry| entry.name == MANIFEST_NAME)
        .ok_or_else(|| RpxError::InvalidArgument("RPX archive is missing manifest.bin".into()))?;
    let manifest_bytes = read_entry(&mut file, manifest_entry, MAX_MANIFEST_BYTES)?;
    let manifest = decode_manifest(&manifest_bytes)?;
    validate_archive_entries(&entries, &manifest)?;

    let requested = manifest
        .total_tiles
        .checked_mul(TILE_BYTES)
        .ok_or_else(|| RpxError::InvalidArgument("RPX tile payload size overflow".into()))?;
    if requested > budget.limit_bytes() {
        return Err(RpxError::ResourceLimit {
            requested_bytes: requested,
            budget_bytes: budget.limit_bytes(),
        });
    }

    // Everything is built in an unpublished candidate. A malformed entry, OOM,
    // or shared Engine budget failure drops this candidate and releases all tile
    // leases; Engine::open_rpx only registers it after this function succeeds.
    let mut document = Document::new_with_tile_memory_budget(
        &manifest.name,
        DocumentMode::Raster,
        manifest.canvas,
        budget,
    )?;

    for layer in &manifest.layers {
        document.add_project_layer(
            layer.id,
            &layer.name,
            layer.visible,
            layer.locked,
            layer.opacity,
        )?;
    }

    let mut by_name: HashMap<&str, &CentralEntry> = HashMap::new();
    by_name
        .try_reserve(entries.len())
        .map_err(allocation_error)?;
    for entry in &entries {
        by_name.insert(entry.name.as_str(), entry);
    }
    for layer in &manifest.layers {
        for tile in &layer.tiles {
            let name = tile_entry_name(layer.id, tile.coord);
            let entry = by_name.get(name.as_str()).copied().ok_or_else(|| {
                RpxError::InvalidArgument(format!("RPX archive is missing {name}"))
            })?;
            let bytes = read_entry(&mut file, entry, TILE_BYTES)?;
            if bytes.len() != TILE_BYTES || crc32(&bytes) != tile.crc32 {
                return Err(RpxError::InvalidArgument(format!(
                    "RPX tile checksum or size mismatch for {name}"
                )));
            }
            document.insert_project_tile(layer.id, tile.coord, &bytes)?;
        }
    }
    Ok(document)
}

fn build_manifest(document: &Document) -> Result<ProjectManifest> {
    let mut layers = Vec::new();
    layers
        .try_reserve_exact(document.layer_ids().len())
        .map_err(allocation_error)?;
    let mut total_tiles = 0usize;

    for id in document.layer_ids().iter().copied() {
        let metadata = document.layer(id).ok_or_else(|| {
            RpxError::Internal(format!("document order references missing layer {}", id.0))
        })?;
        let store = document.layer_store(id).ok_or_else(|| {
            RpxError::Internal(format!("document layer {} has no tile store", id.0))
        })?;
        let mut tiles = Vec::new();
        tiles
            .try_reserve_exact(store.len())
            .map_err(allocation_error)?;
        for (coord, allocation) in store.iter_occupied_tiles() {
            if allocation.is_transparent() {
                continue;
            }
            let grid = document.canvas().tile_grid();
            if coord.x >= grid.tiles_x || coord.y >= grid.tiles_y {
                return Err(RpxError::Internal(format!(
                    "layer {} contains an out-of-canvas tile ({}, {})",
                    id.0, coord.x, coord.y
                )));
            }
            tiles.push(TileRecord {
                coord,
                crc32: crc32(allocation.as_bytes()),
                size: TILE_BYTES as u32,
            });
        }
        tiles.sort_by_key(|tile| (tile.coord.y, tile.coord.x));
        total_tiles = total_tiles
            .checked_add(tiles.len())
            .ok_or_else(|| RpxError::InvalidArgument("RPX tile count overflow".into()))?;
        let name = metadata.name.clone();
        if name.len() > u16::MAX as usize {
            return Err(RpxError::InvalidArgument(
                "RPX layer name is too long".into(),
            ));
        }
        if !metadata.opacity.is_finite() || !(0.0..=1.0).contains(&metadata.opacity) {
            return Err(RpxError::Internal(format!(
                "layer {} has invalid opacity",
                id.0
            )));
        }
        layers.push(LayerRecord {
            id,
            name,
            visible: metadata.visible,
            locked: metadata.locked,
            opacity: metadata.opacity,
            tiles,
        });
    }

    if layers.is_empty() || layers.len() > MAX_LAYER_COUNT {
        return Err(RpxError::InvalidArgument(
            "RPX must contain between 1 and 65534 layers".into(),
        ));
    }
    if total_tiles
        .checked_add(1)
        .is_none_or(|count| count > MAX_ARCHIVE_ENTRIES)
    {
        return Err(RpxError::ResourceLimit {
            requested_bytes: total_tiles.saturating_add(1),
            budget_bytes: MAX_ARCHIVE_ENTRIES,
        });
    }

    Ok(ProjectManifest {
        name: document.name().to_owned(),
        canvas: document.canvas(),
        layers,
        total_tiles,
    })
}

fn encode_manifest(manifest: &ProjectManifest) -> Result<Vec<u8>> {
    let document_name_len = u16::try_from(manifest.name.len())
        .map_err(|_| RpxError::InvalidArgument("RPX document name is too long".into()))?;
    let mut required = 8usize + 2 + 1 + 1 + 4 + 4 + 2 + manifest.name.len() + 4;
    for layer in &manifest.layers {
        let layer_name_len = u16::try_from(layer.name.len())
            .map_err(|_| RpxError::InvalidArgument("RPX layer name is too long".into()))?;
        let layer_size =
            8usize
                + 2
                + usize::from(layer_name_len)
                + 1
                + 1
                + 4
                + 4
                + layer.tiles.len().checked_mul(16).ok_or_else(|| {
                    RpxError::InvalidArgument("RPX manifest size overflow".into())
                })?;
        required = required
            .checked_add(layer_size)
            .ok_or_else(|| RpxError::InvalidArgument("RPX manifest size overflow".into()))?;
    }
    if required > MAX_MANIFEST_BYTES {
        return Err(RpxError::ResourceLimit {
            requested_bytes: required,
            budget_bytes: MAX_MANIFEST_BYTES,
        });
    }

    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(required)
        .map_err(allocation_error)?;
    bytes.extend_from_slice(MANIFEST_MAGIC);
    put_u16(&mut bytes, RPX_FORMAT_VERSION);
    bytes.push(0); // Raster document mode.
    bytes.push(0); // Reserved; must be zero in v1.
    put_u32(&mut bytes, manifest.canvas.width());
    put_u32(&mut bytes, manifest.canvas.height());
    put_u16(&mut bytes, document_name_len);
    bytes.extend_from_slice(manifest.name.as_bytes());
    put_u32(&mut bytes, manifest.layers.len() as u32);

    for layer in &manifest.layers {
        put_u64(&mut bytes, layer.id.0);
        put_u16(&mut bytes, layer.name.len() as u16);
        bytes.extend_from_slice(layer.name.as_bytes());
        let flags = u8::from(layer.visible) | (u8::from(layer.locked) << 1);
        bytes.push(flags);
        bytes.push(0);
        put_u32(&mut bytes, layer.opacity.to_bits());
        put_u32(&mut bytes, layer.tiles.len() as u32);
        for tile in &layer.tiles {
            put_u32(&mut bytes, tile.coord.x);
            put_u32(&mut bytes, tile.coord.y);
            put_u32(&mut bytes, tile.crc32);
            put_u32(&mut bytes, tile.size);
        }
    }
    debug_assert_eq!(bytes.len(), required);
    Ok(bytes)
}

fn decode_manifest(bytes: &[u8]) -> Result<ProjectManifest> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(RpxError::ResourceLimit {
            requested_bytes: bytes.len(),
            budget_bytes: MAX_MANIFEST_BYTES,
        });
    }
    let mut cursor = ManifestCursor { bytes, offset: 0 };
    if cursor.take(8)? != MANIFEST_MAGIC {
        return Err(RpxError::InvalidArgument(
            "RPX manifest magic is invalid".into(),
        ));
    }
    let version = cursor.u16()?;
    if version != RPX_FORMAT_VERSION {
        return Err(RpxError::Unsupported(
            "unsupported RPX major format version",
        ));
    }
    if cursor.u8()? != 0 {
        return Err(RpxError::Unsupported(
            "RPX v1 only supports raster documents",
        ));
    }
    if cursor.u8()? != 0 {
        return Err(RpxError::InvalidArgument(
            "RPX manifest reserved field is nonzero".into(),
        ));
    }
    let width = cursor.u32()?;
    let height = cursor.u32()?;
    let canvas = CanvasSize::new(width, height)?;
    let name = cursor.string_u16()?;
    let layer_count = usize::try_from(cursor.u32()?)
        .map_err(|_| RpxError::InvalidArgument("RPX layer count is not representable".into()))?;
    if layer_count == 0 || layer_count > MAX_LAYER_COUNT {
        return Err(RpxError::InvalidArgument(
            "RPX layer count is outside supported limits".into(),
        ));
    }

    let mut layers = Vec::new();
    layers
        .try_reserve_exact(layer_count)
        .map_err(allocation_error)?;
    let mut ids = HashSet::new();
    ids.try_reserve(layer_count).map_err(allocation_error)?;
    let grid = canvas.tile_grid();
    let mut total_tiles = 0usize;

    for _ in 0..layer_count {
        let id = LayerId(cursor.u64()?);
        if id.0 == 0 || !ids.insert(id.0) {
            return Err(RpxError::InvalidArgument(
                "RPX has a zero or duplicate layer ID".into(),
            ));
        }
        let layer_name = cursor.string_u16()?;
        let flags = cursor.u8()?;
        if flags & !0x03 != 0 || cursor.u8()? != 0 {
            return Err(RpxError::InvalidArgument(
                "RPX layer flags are invalid".into(),
            ));
        }
        let opacity = f32::from_bits(cursor.u32()?);
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(RpxError::InvalidArgument(
                "RPX layer opacity is invalid".into(),
            ));
        }
        let tile_count = usize::try_from(cursor.u32()?)
            .map_err(|_| RpxError::InvalidArgument("RPX tile count is not representable".into()))?;
        total_tiles = total_tiles
            .checked_add(tile_count)
            .ok_or_else(|| RpxError::InvalidArgument("RPX tile count overflow".into()))?;
        if total_tiles
            .checked_add(1)
            .is_none_or(|count| count > MAX_ARCHIVE_ENTRIES)
        {
            return Err(RpxError::ResourceLimit {
                requested_bytes: total_tiles.saturating_add(1),
                budget_bytes: MAX_ARCHIVE_ENTRIES,
            });
        }

        let mut tiles = Vec::new();
        tiles
            .try_reserve_exact(tile_count)
            .map_err(allocation_error)?;
        let mut coords = HashSet::new();
        coords.try_reserve(tile_count).map_err(allocation_error)?;
        let mut previous = None;
        for _ in 0..tile_count {
            let coord = TileCoord::new(cursor.u32()?, cursor.u32()?);
            let checksum = cursor.u32()?;
            let size = cursor.u32()?;
            if coord.x >= grid.tiles_x || coord.y >= grid.tiles_y {
                return Err(RpxError::InvalidArgument(
                    "RPX tile coordinate is outside the canvas".into(),
                ));
            }
            if size as usize != TILE_BYTES {
                return Err(RpxError::InvalidArgument(
                    "RPX tile payload length is invalid".into(),
                ));
            }
            if !coords.insert((coord.x, coord.y)) {
                return Err(RpxError::InvalidArgument(
                    "RPX contains a duplicate tile coordinate".into(),
                ));
            }
            let order = (coord.y, coord.x);
            if previous.is_some_and(|last| order <= last) {
                return Err(RpxError::InvalidArgument(
                    "RPX tile coordinates are not in canonical order".into(),
                ));
            }
            previous = Some(order);
            tiles.push(TileRecord {
                coord,
                crc32: checksum,
                size,
            });
        }
        layers.push(LayerRecord {
            id,
            name: layer_name,
            visible: flags & 1 != 0,
            locked: flags & 2 != 0,
            opacity,
            tiles,
        });
    }
    if !cursor.is_empty() {
        return Err(RpxError::InvalidArgument(
            "RPX manifest has trailing data".into(),
        ));
    }
    Ok(ProjectManifest {
        name,
        canvas,
        layers,
        total_tiles,
    })
}

struct ManifestCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> ManifestCursor<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or_else(|| RpxError::InvalidArgument("RPX manifest offset overflow".into()))?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| RpxError::InvalidArgument("RPX manifest is truncated".into()))?;
        self.offset = end;
        Ok(value)
    }
    fn u8(&mut self) -> Result<u8> {
        let [value] = self.take(1)? else {
            return Err(RpxError::InvalidArgument(
                "RPX manifest is truncated".into(),
            ));
        };
        Ok(*value)
    }
    fn u16(&mut self) -> Result<u16> {
        let bytes: [u8; 2] = self
            .take(2)?
            .try_into()
            .map_err(|_| RpxError::InvalidArgument("RPX manifest is truncated".into()))?;
        Ok(u16::from_le_bytes(bytes))
    }
    fn u32(&mut self) -> Result<u32> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| RpxError::InvalidArgument("RPX manifest is truncated".into()))?;
        Ok(u32::from_le_bytes(bytes))
    }
    fn u64(&mut self) -> Result<u64> {
        let bytes: [u8; 8] = self
            .take(8)?
            .try_into()
            .map_err(|_| RpxError::InvalidArgument("RPX manifest is truncated".into()))?;
        Ok(u64::from_le_bytes(bytes))
    }
    fn string_u16(&mut self) -> Result<String> {
        let len = usize::from(self.u16()?);
        let raw = self.take(len)?;
        let value = std::str::from_utf8(raw).map_err(|error| {
            RpxError::InvalidArgument(format!("RPX string is not UTF-8: {error}"))
        })?;
        Ok(value.to_owned())
    }
    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }
}

fn write_archive(
    file: &mut File,
    document: &Document,
    manifest: &ProjectManifest,
    manifest_bytes: &[u8],
) -> Result<()> {
    let entry_count = manifest.total_tiles + 1;
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(entry_count)
        .map_err(allocation_error)?;

    write_zip_entry(
        file,
        MANIFEST_NAME,
        manifest_bytes,
        crc32(manifest_bytes),
        &mut entries,
    )?;
    for layer in &manifest.layers {
        let store = document.layer_store(layer.id).ok_or_else(|| {
            RpxError::Internal(format!("layer {} disappeared while saving RPX", layer.id.0))
        })?;
        for tile in &layer.tiles {
            let allocation = store
                .shared_tile(tile.coord)
                .ok_or_else(|| RpxError::Internal("tile disappeared while saving RPX".into()))?;
            let bytes = allocation.as_bytes();
            if bytes.len() != TILE_BYTES || crc32(bytes) != tile.crc32 {
                return Err(RpxError::Internal("tile changed while saving RPX".into()));
            }
            let name = tile_entry_name(layer.id, tile.coord);
            write_zip_entry(file, &name, bytes, tile.crc32, &mut entries)?;
        }
    }

    let central_offset = zip_u32(file.stream_position().map_err(io_error)?)?;
    for entry in &entries {
        write_central_entry(file, entry)?;
    }
    let central_end = zip_u32(file.stream_position().map_err(io_error)?)?;
    let central_size = central_end
        .checked_sub(central_offset)
        .ok_or_else(|| RpxError::Internal("RPX central directory size underflow".into()))?;
    let count = u16::try_from(entries.len()).map_err(|_| RpxError::ResourceLimit {
        requested_bytes: entries.len(),
        budget_bytes: MAX_ARCHIVE_ENTRIES,
    })?;

    write_u32(file, ZIP_EOCD_SIGNATURE)?;
    write_u16(file, 0)?;
    write_u16(file, 0)?;
    write_u16(file, count)?;
    write_u16(file, count)?;
    write_u32(file, central_size)?;
    write_u32(file, central_offset)?;
    write_u16(file, 0)?;

    let archive_size = file.stream_position().map_err(io_error)?;
    if archive_size > MAX_ARCHIVE_BYTES {
        return Err(RpxError::ResourceLimit {
            requested_bytes: usize::try_from(archive_size).unwrap_or(usize::MAX),
            budget_bytes: usize::try_from(MAX_ARCHIVE_BYTES).unwrap_or(usize::MAX),
        });
    }
    Ok(())
}

fn write_zip_entry(
    file: &mut File,
    name: &str,
    bytes: &[u8],
    checksum: u32,
    entries: &mut Vec<CentralEntry>,
) -> Result<()> {
    if !valid_entry_name(name) || name.len() > u16::MAX as usize {
        return Err(RpxError::Internal(
            "RPX writer produced an invalid entry path".into(),
        ));
    }
    let offset = zip_u32(file.stream_position().map_err(io_error)?)?;
    let size = zip_u32(bytes.len() as u64)?;
    write_u32(file, ZIP_LOCAL_SIGNATURE)?;
    write_u16(file, 20)?;
    write_u16(file, ZIP_UTF8_FLAG)?;
    write_u16(file, 0)?; // Stored, not compressed.
    write_u16(file, 0)?;
    write_u16(file, 0x21)?; // 1980-01-01, deterministic DOS date.
    write_u32(file, checksum)?;
    write_u32(file, size)?;
    write_u32(file, size)?;
    write_u16(file, name.len() as u16)?;
    write_u16(file, 0)?;
    file.write_all(name.as_bytes()).map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    let mut owned_name = String::new();
    owned_name
        .try_reserve_exact(name.len())
        .map_err(allocation_error)?;
    owned_name.push_str(name);
    entries.push(CentralEntry {
        name: owned_name,
        crc32: checksum,
        size,
        local_offset: offset,
        data_offset: u64::from(offset) + ZIP_LOCAL_LEN as u64 + name.len() as u64,
    });
    Ok(())
}

fn write_central_entry(file: &mut File, entry: &CentralEntry) -> Result<()> {
    write_u32(file, ZIP_CENTRAL_SIGNATURE)?;
    write_u16(file, 20)?;
    write_u16(file, 20)?;
    write_u16(file, ZIP_UTF8_FLAG)?;
    write_u16(file, 0)?;
    write_u16(file, 0)?;
    write_u16(file, 0x21)?;
    write_u32(file, entry.crc32)?;
    write_u32(file, entry.size)?;
    write_u32(file, entry.size)?;
    write_u16(file, entry.name.len() as u16)?;
    write_u16(file, 0)?;
    write_u16(file, 0)?;
    write_u16(file, 0)?;
    write_u16(file, 0)?;
    write_u32(file, 0)?;
    write_u32(file, entry.local_offset)?;
    file.write_all(entry.name.as_bytes()).map_err(io_error)
}

fn verify_archive(path: &Path) -> Result<()> {
    let mut file = File::open(path).map_err(io_error)?;
    let len = file.metadata().map_err(io_error)?.len();
    let entries = parse_archive(&mut file, len)?;
    let manifest = entries
        .iter()
        .find(|entry| entry.name == MANIFEST_NAME)
        .ok_or_else(|| RpxError::InvalidArgument("RPX archive is missing manifest.bin".into()))?;
    let bytes = read_entry(&mut file, manifest, MAX_MANIFEST_BYTES)?;
    let decoded = decode_manifest(&bytes)?;
    validate_archive_entries(&entries, &decoded)
}

fn parse_archive(file: &mut File, file_len: u64) -> Result<Vec<CentralEntry>> {
    if file_len < ZIP_EOCD_LEN as u64 || file_len > MAX_ARCHIVE_BYTES {
        return Err(RpxError::InvalidArgument(
            "RPX archive size is invalid".into(),
        ));
    }
    let tail_len = usize::try_from(file_len.min(65_557))
        .map_err(|_| RpxError::InvalidArgument("RPX archive tail size is invalid".into()))?;
    let mut tail = Vec::new();
    tail.try_reserve_exact(tail_len).map_err(allocation_error)?;
    tail.resize(tail_len, 0);
    file.seek(SeekFrom::Start(file_len - tail_len as u64))
        .map_err(io_error)?;
    file.read_exact(&mut tail).map_err(io_error)?;

    // RPX v1 never writes a ZIP comment, so EOCD must occupy the final 22 bytes.
    // Do not scan arbitrary central-directory bytes for a forged signature.
    if tail.len() < ZIP_EOCD_LEN {
        return Err(RpxError::InvalidArgument(
            "RPX ZIP end record is truncated".into(),
        ));
    }
    let eocd_index = tail.len() - ZIP_EOCD_LEN;
    if read_u32_at(&tail, eocd_index)? != ZIP_EOCD_SIGNATURE {
        return Err(RpxError::InvalidArgument(
            "RPX ZIP end record is missing".into(),
        ));
    }
    let eocd = &tail[eocd_index..];
    let comment_len = usize::from(read_u16_at(eocd, 20)?);
    if comment_len != 0 || eocd.len() != ZIP_EOCD_LEN {
        return Err(RpxError::InvalidArgument(
            "RPX ZIP comments or trailing bytes are not supported".into(),
        ));
    }
    if read_u16_at(eocd, 4)? != 0 || read_u16_at(eocd, 6)? != 0 {
        return Err(RpxError::Unsupported(
            "multi-disk ZIP archives are not supported",
        ));
    }
    let entries_disk = usize::from(read_u16_at(eocd, 8)?);
    let entry_count = usize::from(read_u16_at(eocd, 10)?);
    if entries_disk != entry_count || entry_count == 0 || entry_count > MAX_ARCHIVE_ENTRIES {
        return Err(RpxError::InvalidArgument(
            "RPX ZIP entry count is invalid".into(),
        ));
    }
    let central_size = u64::from(read_u32_at(eocd, 12)?);
    let central_offset = u64::from(read_u32_at(eocd, 16)?);
    let eocd_offset = file_len - tail_len as u64 + eocd_index as u64;
    if central_offset.checked_add(central_size) != Some(eocd_offset) {
        return Err(RpxError::InvalidArgument(
            "RPX central directory bounds are invalid".into(),
        ));
    }

    let mut entries = Vec::new();
    entries
        .try_reserve_exact(entry_count)
        .map_err(allocation_error)?;
    let mut names = HashSet::new();
    names.try_reserve(entry_count).map_err(allocation_error)?;
    let central_end = central_offset + central_size;
    let mut position = central_offset;

    for _ in 0..entry_count {
        if position
            .checked_add(ZIP_CENTRAL_LEN as u64)
            .is_none_or(|end| end > central_end)
        {
            return Err(RpxError::InvalidArgument(
                "RPX central directory is truncated".into(),
            ));
        }
        file.seek(SeekFrom::Start(position)).map_err(io_error)?;
        let mut header = [0u8; ZIP_CENTRAL_LEN];
        file.read_exact(&mut header).map_err(io_error)?;
        if read_u32_at(&header, 0)? != ZIP_CENTRAL_SIGNATURE {
            return Err(RpxError::InvalidArgument(
                "RPX central directory signature is invalid".into(),
            ));
        }
        let flags = read_u16_at(&header, 8)?;
        let method = read_u16_at(&header, 10)?;
        let checksum = read_u32_at(&header, 16)?;
        let compressed = read_u32_at(&header, 20)?;
        let uncompressed = read_u32_at(&header, 24)?;
        let name_len = usize::from(read_u16_at(&header, 28)?);
        let extra_len = usize::from(read_u16_at(&header, 30)?);
        let comment_len = usize::from(read_u16_at(&header, 32)?);
        let disk = read_u16_at(&header, 34)?;
        let local_offset = read_u32_at(&header, 42)?;
        if flags != ZIP_UTF8_FLAG || method != 0 || compressed != uncompressed || disk != 0 {
            return Err(RpxError::Unsupported(
                "RPX must use single-disk, unencrypted ZIP stored entries",
            ));
        }
        if compressed == u32::MAX || local_offset == u32::MAX || name_len == 0 || name_len > 255 {
            return Err(RpxError::InvalidArgument(
                "RPX ZIP entry metadata is invalid".into(),
            ));
        }
        let variable_len = name_len
            .checked_add(extra_len)
            .and_then(|value| value.checked_add(comment_len))
            .ok_or_else(|| RpxError::InvalidArgument("RPX ZIP entry length overflow".into()))?;
        let next = position
            .checked_add(ZIP_CENTRAL_LEN as u64)
            .and_then(|value| value.checked_add(variable_len as u64))
            .ok_or_else(|| {
                RpxError::InvalidArgument("RPX central directory offset overflow".into())
            })?;
        if next > central_end {
            return Err(RpxError::InvalidArgument(
                "RPX central directory entry is truncated".into(),
            ));
        }
        let mut name_bytes = Vec::new();
        name_bytes
            .try_reserve_exact(name_len)
            .map_err(allocation_error)?;
        name_bytes.resize(name_len, 0);
        file.read_exact(&mut name_bytes).map_err(io_error)?;
        let name = String::from_utf8(name_bytes).map_err(|error| {
            RpxError::InvalidArgument(format!("RPX entry name is not UTF-8: {error}"))
        })?;
        if !valid_entry_name(&name) || !names.insert(name.clone()) {
            return Err(RpxError::InvalidArgument(
                "RPX archive contains an unsafe or duplicate entry path".into(),
            ));
        }
        entries.push(CentralEntry {
            name,
            crc32: checksum,
            size: uncompressed,
            local_offset,
            data_offset: 0,
        });
        position = next;
    }
    if position != central_end {
        return Err(RpxError::InvalidArgument(
            "RPX central directory has unexpected trailing data".into(),
        ));
    }

    // Validate every local header against its central record and reject overlapping
    // payload ranges. Only stored entries are accepted, so no decompression occurs.
    let mut ranges = Vec::new();
    ranges
        .try_reserve_exact(entries.len())
        .map_err(allocation_error)?;
    for entry in &mut entries {
        let start = u64::from(entry.local_offset);
        if start
            .checked_add(ZIP_LOCAL_LEN as u64)
            .is_none_or(|end| end > central_offset)
        {
            return Err(RpxError::InvalidArgument(
                "RPX local entry offset is invalid".into(),
            ));
        }
        file.seek(SeekFrom::Start(start)).map_err(io_error)?;
        let mut header = [0u8; ZIP_LOCAL_LEN];
        file.read_exact(&mut header).map_err(io_error)?;
        if read_u32_at(&header, 0)? != ZIP_LOCAL_SIGNATURE
            || read_u16_at(&header, 6)? != ZIP_UTF8_FLAG
            || read_u16_at(&header, 8)? != 0
            || read_u32_at(&header, 14)? != entry.crc32
            || read_u32_at(&header, 18)? != entry.size
            || read_u32_at(&header, 22)? != entry.size
        {
            return Err(RpxError::InvalidArgument(
                "RPX local ZIP header disagrees with its directory".into(),
            ));
        }
        let name_len = usize::from(read_u16_at(&header, 26)?);
        let extra_len = usize::from(read_u16_at(&header, 28)?);
        if name_len != entry.name.len() {
            return Err(RpxError::InvalidArgument(
                "RPX local ZIP entry name length is invalid".into(),
            ));
        }
        let mut name = Vec::new();
        name.try_reserve_exact(name_len).map_err(allocation_error)?;
        name.resize(name_len, 0);
        file.read_exact(&mut name).map_err(io_error)?;
        if name.as_slice() != entry.name.as_bytes() {
            return Err(RpxError::InvalidArgument(
                "RPX local ZIP entry name disagrees with its directory".into(),
            ));
        }
        let data_offset = start
            .checked_add(ZIP_LOCAL_LEN as u64)
            .and_then(|value| value.checked_add(name_len as u64))
            .and_then(|value| value.checked_add(extra_len as u64))
            .ok_or_else(|| RpxError::InvalidArgument("RPX local data offset overflow".into()))?;
        let local_end = data_offset
            .checked_add(u64::from(entry.size))
            .ok_or_else(|| RpxError::InvalidArgument("RPX local payload size overflow".into()))?;
        if local_end > central_offset {
            return Err(RpxError::InvalidArgument(
                "RPX entry payload overlaps the central directory".into(),
            ));
        }
        entry.data_offset = data_offset;
        ranges.push((start, local_end));
    }
    ranges.sort_unstable_by_key(|range| range.0);
    for pair in ranges.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err(RpxError::InvalidArgument("RPX ZIP entries overlap".into()));
        }
    }

    // Verify the CRC of every member before the document candidate is constructed.
    for entry in &entries {
        if crc32_file(file, entry.data_offset, u64::from(entry.size))? != entry.crc32 {
            return Err(RpxError::InvalidArgument(format!(
                "RPX checksum failed for {}",
                entry.name
            )));
        }
    }
    Ok(entries)
}

fn validate_archive_entries(entries: &[CentralEntry], manifest: &ProjectManifest) -> Result<()> {
    if entries.len() != manifest.total_tiles + 1 {
        return Err(RpxError::InvalidArgument(
            "RPX archive entry count does not match its manifest".into(),
        ));
    }
    let mut expected = HashSet::new();
    expected
        .try_reserve(entries.len())
        .map_err(allocation_error)?;
    expected.insert(MANIFEST_NAME.to_owned());
    for layer in &manifest.layers {
        for tile in &layer.tiles {
            expected.insert(tile_entry_name(layer.id, tile.coord));
        }
    }
    for entry in entries {
        if !expected.remove(&entry.name) {
            return Err(RpxError::InvalidArgument(format!(
                "RPX archive contains an unreferenced entry: {}",
                entry.name
            )));
        }
    }
    if !expected.is_empty() {
        return Err(RpxError::InvalidArgument(
            "RPX manifest references missing tile entries".into(),
        ));
    }

    let mut by_name: HashMap<&str, &CentralEntry> = HashMap::new();
    by_name
        .try_reserve(entries.len())
        .map_err(allocation_error)?;
    for entry in entries {
        by_name.insert(entry.name.as_str(), entry);
    }
    for layer in &manifest.layers {
        for tile in &layer.tiles {
            let name = tile_entry_name(layer.id, tile.coord);
            let entry = by_name.get(name.as_str()).copied().ok_or_else(|| {
                RpxError::InvalidArgument(format!("RPX archive is missing {name}"))
            })?;
            if entry.size != tile.size || entry.crc32 != tile.crc32 {
                return Err(RpxError::InvalidArgument(format!(
                    "RPX tile directory metadata disagrees with manifest for {name}"
                )));
            }
        }
    }
    Ok(())
}

fn read_entry(file: &mut File, entry: &CentralEntry, max_size: usize) -> Result<Vec<u8>> {
    let len = entry.size as usize;
    if len > max_size {
        return Err(RpxError::ResourceLimit {
            requested_bytes: len,
            budget_bytes: max_size,
        });
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(allocation_error)?;
    bytes.resize(len, 0);
    file.seek(SeekFrom::Start(entry.data_offset))
        .map_err(io_error)?;
    file.read_exact(&mut bytes).map_err(io_error)?;
    Ok(bytes)
}

pub(crate) fn crc32_file(file: &mut File, offset: u64, size: u64) -> Result<u32> {
    file.seek(SeekFrom::Start(offset)).map_err(io_error)?;
    let mut remaining = size;
    let mut checksum = !0u32;
    let mut buffer = [0u8; 16 * 1024];
    while remaining > 0 {
        let count = usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
        file.read_exact(&mut buffer[..count]).map_err(io_error)?;
        checksum = crc32_update(checksum, &buffer[..count]);
        remaining -= count as u64;
    }
    Ok(!checksum)
}

const fn make_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 != 0 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = make_crc_table();

pub(crate) fn crc32_update(mut checksum: u32, bytes: &[u8]) -> u32 {
    for byte in bytes {
        let index = ((checksum ^ u32::from(*byte)) & 0xff) as usize;
        checksum = CRC32_TABLE[index] ^ (checksum >> 8);
    }
    checksum
}

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    !crc32_update(!0u32, bytes)
}

fn tile_entry_name(layer: LayerId, coord: TileCoord) -> String {
    format!("tiles/{}/{}/{}.rgba", layer.0, coord.y, coord.x)
}

fn valid_entry_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains(':') {
        return false;
    }
    if name == MANIFEST_NAME {
        return true;
    }
    if !name.starts_with("tiles/") || name.len() > 255 {
        return false;
    }
    name.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u16(writer: &mut impl Write, value: u16) -> Result<()> {
    writer.write_all(&value.to_le_bytes()).map_err(io_error)
}
fn write_u32(writer: &mut impl Write, value: u32) -> Result<()> {
    writer.write_all(&value.to_le_bytes()).map_err(io_error)
}
fn read_u16_at(bytes: &[u8], offset: usize) -> Result<u16> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| RpxError::InvalidArgument("RPX ZIP record offset overflow".into()))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| RpxError::InvalidArgument("RPX ZIP record is truncated".into()))?;
    let record: [u8; 2] = slice
        .try_into()
        .map_err(|_| RpxError::InvalidArgument("RPX ZIP record is truncated".into()))?;
    Ok(u16::from_le_bytes(record))
}
fn read_u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| RpxError::InvalidArgument("RPX ZIP record offset overflow".into()))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| RpxError::InvalidArgument("RPX ZIP record is truncated".into()))?;
    let record: [u8; 4] = slice
        .try_into()
        .map_err(|_| RpxError::InvalidArgument("RPX ZIP record is truncated".into()))?;
    Ok(u32::from_le_bytes(record))
}
fn zip_u32(value: u64) -> Result<u32> {
    u32::try_from(value).map_err(|_| RpxError::ResourceLimit {
        requested_bytes: usize::try_from(value).unwrap_or(usize::MAX),
        budget_bytes: u32::MAX as usize,
    })
}
fn allocation_error(error: std::collections::TryReserveError) -> RpxError {
    RpxError::Internal(format!("unable to reserve RPX storage: {error}"))
}
fn io_error(error: std::io::Error) -> RpxError {
    RpxError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::DocumentMode;

    fn temp_file(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "wolf-rpx-{label}-{}-{stamp}.rpx",
            std::process::id()
        ))
    }

    fn source_document() -> Document {
        let canvas = CanvasSize::new(513, 300).unwrap();
        let mut document = Document::new("RPX round-trip", DocumentMode::Raster, canvas).unwrap();
        let background = document.add_layer("Background").unwrap();
        let ink = document.add_layer("Ink").unwrap();
        document.set_pixel(background.0, 1, 1, 0xffff_0000).unwrap();
        document
            .set_pixel(background.0, 512, 299, 0x8000_ff00)
            .unwrap();
        document.set_pixel(ink.0, 256, 42, 0xff12_3456).unwrap();
        document.set_layer_visible(background, false).unwrap();
        document.set_layer_locked(ink, true).unwrap();
        document.set_layer_opacity(ink, 0.625).unwrap();
        document.move_layer(background, 1).unwrap();
        document
    }

    #[test]
    fn rpx_round_trip_preserves_canvas_layer_order_metadata_and_exact_pixels() {
        let path = temp_file("round-trip");
        let source = source_document();
        save_document(&source, &path).unwrap();

        let budget = Arc::new(TileMemoryBudget::new(8 * TILE_BYTES));
        let loaded = load_document(&path, budget.clone()).unwrap();
        assert_eq!(loaded.name(), "RPX round-trip");
        assert_eq!(loaded.canvas(), source.canvas());
        assert_eq!(loaded.layer_ids(), source.layer_ids());
        assert_eq!(loaded.tiles_allocated(), source.tiles_allocated());
        assert_eq!(
            budget.used_bytes(),
            source.tiles_allocated() as usize * TILE_BYTES
        );
        for id in source.layer_ids() {
            let expected = source.layer(*id).unwrap();
            let actual = loaded.layer(*id).unwrap();
            assert_eq!(actual.name, expected.name);
            assert_eq!(actual.visible, expected.visible);
            assert_eq!(actual.locked, expected.locked);
            assert_eq!(actual.opacity, expected.opacity);
            let expected_tiles = source.layer_store(*id).unwrap();
            let actual_tiles = loaded.layer_store(*id).unwrap();
            for coord in expected_tiles.sorted_coords() {
                assert_eq!(
                    actual_tiles.shared_tile(coord).unwrap().as_bytes(),
                    expected_tiles.shared_tile(coord).unwrap().as_bytes()
                );
            }
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn archive_is_deterministic_for_identical_documents() {
        let first = source_document();
        let second = source_document();
        let a = temp_file("deterministic-a");
        let b = temp_file("deterministic-b");
        save_document(&first, &a).unwrap();
        save_document(&second, &b).unwrap();
        assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
    }

    #[test]
    fn corrupted_tile_payload_is_rejected_by_crc_before_document_publication() {
        let path = temp_file("crc");
        save_document(&source_document(), &path).unwrap();
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let len = file.metadata().unwrap().len();
        let entries = parse_archive(&mut file, len).unwrap();
        let tile = entries
            .iter()
            .find(|entry| entry.name.starts_with("tiles/"))
            .unwrap();
        file.seek(SeekFrom::Start(tile.data_offset + 11)).unwrap();
        let mut byte = [0u8; 1];
        file.read_exact(&mut byte).unwrap();
        byte[0] ^= 0x80;
        file.seek(SeekFrom::Start(tile.data_offset + 11)).unwrap();
        file.write_all(&byte).unwrap();
        file.sync_all().unwrap();
        assert!(load_document(&path, Arc::new(TileMemoryBudget::new(8 * TILE_BYTES))).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn unsupported_manifest_version_and_path_traversal_are_rejected() {
        let mut manifest = encode_manifest(&build_manifest(&source_document()).unwrap()).unwrap();
        manifest[8] = 0xff;
        manifest[9] = 0x7f;
        assert!(matches!(
            decode_manifest(&manifest),
            Err(RpxError::Unsupported(_))
        ));
        assert!(!valid_entry_name("../manifest.bin"));
        assert!(!valid_entry_name("tiles/1/../secret"));
        assert!(!valid_entry_name("/tiles/1/0/0.rgba"));
        assert!(!valid_entry_name("tiles\\1\\0\\0.rgba"));
        assert!(valid_entry_name("tiles/1/0/0.rgba"));
    }

    #[test]
    fn malformed_manifest_trailing_bytes_and_duplicate_tiles_are_rejected() {
        let document = source_document();
        let manifest = build_manifest(&document).unwrap();
        let mut bytes = encode_manifest(&manifest).unwrap();
        bytes.push(0);
        assert!(decode_manifest(&bytes).is_err());

        let mut invalid = manifest;
        let first_layer = invalid
            .layers
            .iter_mut()
            .find(|layer| !layer.tiles.is_empty())
            .unwrap();
        let duplicate = TileRecord {
            coord: first_layer.tiles[0].coord,
            crc32: first_layer.tiles[0].crc32,
            size: first_layer.tiles[0].size,
        };
        first_layer.tiles.push(duplicate);
        first_layer
            .tiles
            .sort_by_key(|tile| (tile.coord.y, tile.coord.x));
        invalid.total_tiles += 1;
        let encoded = encode_manifest(&invalid).unwrap();
        assert!(decode_manifest(&encoded).is_err());
    }

    #[test]
    fn replacing_an_existing_project_is_atomic_and_leaves_a_readable_archive() {
        let path = temp_file("replace");
        let mut first = source_document();
        save_document(&first, &path).unwrap();
        let writable_layer = first
            .layer_ids()
            .iter()
            .copied()
            .find(|id| first.layer(*id).is_some_and(|metadata| !metadata.locked))
            .expect("source fixture contains an unlocked layer");
        first
            .set_pixel(writable_layer.0, 8, 8, 0xffab_cdef)
            .unwrap();
        save_document(&first, &path).unwrap();
        let loaded = load_document(&path, Arc::new(TileMemoryBudget::new(8 * TILE_BYTES))).unwrap();
        let layer = writable_layer;
        assert_eq!(
            loaded.layer_store(layer).unwrap().pixel(8, 8),
            first.layer_store(layer).unwrap().pixel(8, 8)
        );
        fs::remove_file(path).unwrap();
    }
}
