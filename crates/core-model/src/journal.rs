//! Incremental crash-recovery journal for RPX documents.
//!
//! The canonical RPX/autosave remains a bounded checkpoint. WAL transactions
//! contain only changed 256x256 tiles plus the current layer metadata/order.
//! Every complete transaction is checksummed and sequence-numbered. A torn
//! final transaction is truncated to the last committed boundary; a complete
//! transaction with invalid integrity data is rejected so callers can fall
//! back to a validated RPX checkpoint.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use core_raster::{TILE_BYTES, TileAllocation, TileCoord};

use crate::document::Document;
use crate::error::{Result, RpxError};
use crate::raster_layer::LayerId;

const JOURNAL_MAGIC: &[u8; 8] = b"DZPWAL01";
const JOURNAL_VERSION: u16 = 1;
const JOURNAL_HEADER_LEN: usize = 36;
const RECORD_MAGIC: &[u8; 4] = b"TXN1";
const COMMIT_MAGIC: &[u8; 4] = b"CMIT";
const RECORD_HEADER_LEN: usize = 24;
const COMMIT_FOOTER_LEN: usize = 16;
const DELTA_MAGIC: &[u8; 8] = b"DZPDLT01";
const DELTA_VERSION: u16 = 1;

/// Maximum one committed delta. Larger operations are checkpointed to RPX.
pub const MAX_JOURNAL_RECORD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct RecoverySnapshot {
    layers: Vec<SnapshotLayer>,
}

#[derive(Clone)]
struct SnapshotLayer {
    id: LayerId,
    name: String,
    visible: bool,
    locked: bool,
    opacity_bits: u32,
    tiles: HashMap<TileCoord, Weak<TileAllocation>>,
}

struct TileDelta {
    layer: LayerId,
    coord: TileCoord,
    allocation: Option<Arc<TileAllocation>>,
}

#[derive(Debug)]
struct DecodedLayer {
    id: LayerId,
    order: usize,
    name: String,
    visible: bool,
    locked: bool,
    opacity: f32,
}

#[derive(Debug)]
struct DecodedTile {
    layer: LayerId,
    coord: TileCoord,
    bytes: Option<Vec<u8>>,
}

impl RecoverySnapshot {
    /// Captures layer metadata and weak tile identities without retaining pixel payloads.
    pub fn capture(document: &Document) -> Result<Self> {
        let mut layers = Vec::new();
        layers
            .try_reserve_exact(document.layer_ids().len())
            .map_err(allocation_error)?;
        for id in document.layer_ids() {
            let metadata = document.layer(*id).ok_or_else(|| {
                RpxError::Internal(format!(
                    "layer {} has no metadata during recovery snapshot",
                    id.0
                ))
            })?;
            let store = document.layer_store(*id).ok_or_else(|| {
                RpxError::Internal(format!(
                    "layer {} has no tile store during recovery snapshot",
                    id.0
                ))
            })?;
            let mut name = String::new();
            name.try_reserve_exact(metadata.name.len())
                .map_err(allocation_error)?;
            name.push_str(&metadata.name);
            let mut tiles = HashMap::new();
            tiles.try_reserve(store.len()).map_err(allocation_error)?;
            for (coord, allocation) in store.iter_occupied_tiles() {
                tiles.insert(coord, Arc::downgrade(allocation));
            }
            layers.push(SnapshotLayer {
                id: *id,
                name,
                visible: metadata.visible,
                locked: metadata.locked,
                opacity_bits: metadata.opacity.to_bits(),
                tiles,
            });
        }
        Ok(Self { layers })
    }

    /// Serializes only changed/removed tile payloads and the current layer state.
    /// Returns None when the document is identical to the previous snapshot.
    pub fn encode_delta(&self, current: &Self) -> Result<Option<Vec<u8>>> {
        let mut changes = Vec::new();
        for current_layer in &current.layers {
            let previous_layer = self
                .layers
                .iter()
                .find(|layer| layer.id == current_layer.id);
            for (coord, allocation_weak) in &current_layer.tiles {
                let unchanged = previous_layer
                    .and_then(|previous| previous.tiles.get(coord))
                    .is_some_and(|previous| Weak::ptr_eq(previous, allocation_weak));
                if !unchanged {
                    let allocation = allocation_weak.upgrade().ok_or_else(|| {
                        RpxError::Internal(
                            "current recovery snapshot lost a live tile allocation".into(),
                        )
                    })?;
                    changes.push(TileDelta {
                        layer: current_layer.id,
                        coord: *coord,
                        allocation: Some(allocation),
                    });
                }
            }
        }
        for previous_layer in &self.layers {
            let Some(current_layer) = current
                .layers
                .iter()
                .find(|layer| layer.id == previous_layer.id)
            else {
                continue; // Removing a whole layer is represented by layer metadata.
            };
            for coord in previous_layer.tiles.keys() {
                if !current_layer.tiles.contains_key(coord) {
                    changes.push(TileDelta {
                        layer: previous_layer.id,
                        coord: *coord,
                        allocation: None,
                    });
                }
            }
        }

        let metadata_changed = self.layers.len() != current.layers.len()
            || self
                .layers
                .iter()
                .zip(&current.layers)
                .any(|(left, right)| {
                    left.id != right.id
                        || left.name != right.name
                        || left.visible != right.visible
                        || left.locked != right.locked
                        || left.opacity_bits != right.opacity_bits
                });
        if !metadata_changed && changes.is_empty() {
            return Ok(None);
        }

        changes.sort_unstable_by_key(|change| (change.layer.0, change.coord.y, change.coord.x));
        let mut total = 18usize;
        for layer in &current.layers {
            total = total
                .checked_add(19)
                .and_then(|value| value.checked_add(layer.name.len()))
                .ok_or_else(|| record_limit_error(usize::MAX))?;
            if layer.name.len() > u16::MAX as usize {
                return Err(RpxError::InvalidArgument(
                    "recovery layer name is too long".into(),
                ));
            }
        }
        for change in &changes {
            total = total
                .checked_add(17)
                .ok_or_else(|| record_limit_error(usize::MAX))?;
            if let Some(allocation) = &change.allocation {
                if allocation.as_bytes().len() != TILE_BYTES {
                    return Err(RpxError::Internal(
                        "recovery snapshot contains a malformed tile".into(),
                    ));
                }
                total = total
                    .checked_add(TILE_BYTES)
                    .ok_or_else(|| record_limit_error(usize::MAX))?;
            }
        }
        if total > MAX_JOURNAL_RECORD_BYTES {
            return Err(record_limit_error(total));
        }
        if current.layers.len() > u32::MAX as usize || changes.len() > u32::MAX as usize {
            return Err(record_limit_error(total));
        }

        let mut output = Vec::new();
        output.try_reserve_exact(total).map_err(allocation_error)?;
        output.extend_from_slice(DELTA_MAGIC);
        put_u16(&mut output, DELTA_VERSION);
        put_u32(&mut output, current.layers.len() as u32);
        put_u32(&mut output, changes.len() as u32);
        for (order, layer) in current.layers.iter().enumerate() {
            put_u64(&mut output, layer.id.0);
            put_u32(&mut output, order as u32);
            let flags = u8::from(layer.visible) | (u8::from(layer.locked) << 1);
            output.push(flags);
            put_u32(&mut output, layer.opacity_bits);
            put_u16(&mut output, layer.name.len() as u16);
            output.extend_from_slice(layer.name.as_bytes());
        }
        for change in changes {
            put_u64(&mut output, change.layer.0);
            put_u32(&mut output, change.coord.x);
            put_u32(&mut output, change.coord.y);
            match change.allocation {
                Some(allocation) => {
                    output.push(1);
                    output.extend_from_slice(allocation.as_bytes());
                }
                None => output.push(0),
            }
        }
        debug_assert_eq!(output.len(), total);
        Ok(Some(output))
    }
}

/// Durable append-only journal. Methods reopen the file for each transaction so
/// no file descriptor is retained across Android activity lifecycle transitions.
pub struct RecoveryJournal;

impl RecoveryJournal {
    /// Atomically replaces a journal with an empty header bound to a checkpoint RPX.
    pub fn reset(path: &Path, base_rpx: &Path, document_id: u64) -> Result<()> {
        let (base_len, base_crc) = fingerprint(base_rpx)?;
        let header = encode_header(document_id, base_len, base_crc);
        let parent = path.parent().ok_or_else(|| {
            RpxError::InvalidArgument("journal path has no parent directory".into())
        })?;
        fs::create_dir_all(parent).map_err(io_error)?;
        let temporary = temporary_path(path);
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)
            .map_err(io_error)?;
        file.write_all(&header).map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        drop(file);
        fs::rename(&temporary, path).map_err(io_error)?;
        sync_directory(parent)?;
        Ok(())
    }

    /// Returns true only when the journal's base fingerprint matches this RPX.
    pub fn matches_base(path: &Path, base_rpx: &Path, document_id: u64) -> Result<bool> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(io_error(error)),
        };
        let header = match read_header(&mut file) {
            Ok(header) => header,
            Err(_) => return Ok(false),
        };
        if header.document_id != document_id {
            return Ok(false);
        }
        let (base_len, base_crc) = fingerprint(base_rpx)?;
        Ok(header.base_len == base_len && header.base_crc == base_crc)
    }

    /// Appends one complete checksummed transaction and calls sync_all before returning.
    pub fn append(path: &Path, document_id: u64, payload: &[u8]) -> Result<u64> {
        if payload.is_empty() || payload.len() > MAX_JOURNAL_RECORD_BYTES {
            return Err(record_limit_error(payload.len()));
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(io_error)?;
        let header = read_header(&mut file)?;
        if header.document_id != document_id {
            return Err(RpxError::InvalidArgument(
                "journal document ID does not match".into(),
            ));
        }
        let next_sequence = scan_records(&mut file, |_, _| Ok(()))?;
        let start = file.metadata().map_err(io_error)?.len();
        let record_header = encode_record_header(next_sequence, payload);
        let transaction_crc = transaction_crc(&record_header, payload);
        let mut footer = Vec::with_capacity(COMMIT_FOOTER_LEN);
        footer.extend_from_slice(COMMIT_MAGIC);
        put_u64(&mut footer, next_sequence);
        put_u32(&mut footer, transaction_crc);
        file.seek(SeekFrom::Start(start)).map_err(io_error)?;
        let write_result = (|| -> std::io::Result<()> {
            file.write_all(&record_header)?;
            file.write_all(payload)?;
            file.write_all(&footer)?;
            file.sync_all()
        })();
        if let Err(error) = write_result {
            let _ = file.set_len(start);
            let _ = file.sync_all();
            return Err(io_error(error));
        }
        Ok(next_sequence)
    }

    /// Replays every committed transaction. An incomplete tail is truncated;
    /// a complete record with a bad CRC, sequence or delta is rejected.
    pub fn replay(
        path: &Path,
        base_rpx: &Path,
        document_id: u64,
        document: &mut Document,
    ) -> Result<u64> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(io_error)?;
        let header = read_header(&mut file)?;
        if header.document_id != document_id {
            return Err(RpxError::InvalidArgument(
                "journal document ID does not match".into(),
            ));
        }
        let (base_len, base_crc) = fingerprint(base_rpx)?;
        if header.base_len != base_len || header.base_crc != base_crc {
            return Err(RpxError::InvalidArgument(
                "journal checkpoint fingerprint does not match".into(),
            ));
        }
        let mut applied = 0u64;
        scan_records(&mut file, |sequence, payload| {
            apply_delta(document, payload)?;
            applied = sequence;
            Ok(())
        })?;
        Ok(applied)
    }
}

#[derive(Debug, Clone, Copy)]
struct JournalHeader {
    document_id: u64,
    base_len: u64,
    base_crc: u32,
}

fn encode_header(document_id: u64, base_len: u64, base_crc: u32) -> [u8; JOURNAL_HEADER_LEN] {
    let mut bytes = [0u8; JOURNAL_HEADER_LEN];
    let mut output = Vec::with_capacity(JOURNAL_HEADER_LEN);
    output.extend_from_slice(JOURNAL_MAGIC);
    put_u16(&mut output, JOURNAL_VERSION);
    put_u16(&mut output, JOURNAL_HEADER_LEN as u16);
    put_u64(&mut output, document_id);
    put_u64(&mut output, base_len);
    put_u32(&mut output, base_crc);
    let checksum = crate::rpx::crc32(&output);
    put_u32(&mut output, checksum);
    bytes.copy_from_slice(&output);
    bytes
}

fn read_header(file: &mut File) -> Result<JournalHeader> {
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let mut bytes = [0u8; JOURNAL_HEADER_LEN];
    file.read_exact(&mut bytes).map_err(io_error)?;
    if &bytes[..8] != JOURNAL_MAGIC
        || read_u16(&bytes, 8)? != JOURNAL_VERSION
        || read_u16(&bytes, 10)? as usize != JOURNAL_HEADER_LEN
        || crate::rpx::crc32(&bytes[..JOURNAL_HEADER_LEN - 4])
            != read_u32(&bytes, JOURNAL_HEADER_LEN - 4)?
    {
        return Err(RpxError::InvalidArgument(
            "journal header is invalid".into(),
        ));
    }
    Ok(JournalHeader {
        document_id: read_u64(&bytes, 12)?,
        base_len: read_u64(&bytes, 20)?,
        base_crc: read_u32(&bytes, 28)?,
    })
}

fn encode_record_header(sequence: u64, payload: &[u8]) -> [u8; RECORD_HEADER_LEN] {
    let mut bytes = [0u8; RECORD_HEADER_LEN];
    bytes[..4].copy_from_slice(RECORD_MAGIC);
    bytes[4..12].copy_from_slice(&sequence.to_le_bytes());
    bytes[12..16].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes[16..20].copy_from_slice(&crate::rpx::crc32(payload).to_le_bytes());
    let checksum = crate::rpx::crc32(&bytes[..20]);
    bytes[20..24].copy_from_slice(&checksum.to_le_bytes());
    bytes
}

fn transaction_crc(header: &[u8; RECORD_HEADER_LEN], payload: &[u8]) -> u32 {
    let checksum = crate::rpx::crc32_update(!0u32, header);
    !crate::rpx::crc32_update(checksum, payload)
}

fn scan_records(file: &mut File, mut apply: impl FnMut(u64, &[u8]) -> Result<()>) -> Result<u64> {
    let file_len = file.metadata().map_err(io_error)?.len();
    let mut position = JOURNAL_HEADER_LEN as u64;
    let mut expected_sequence = 1u64;
    while position < file_len {
        let remaining = file_len - position;
        if remaining < RECORD_HEADER_LEN as u64 {
            truncate_tail(file, position)?;
            break;
        }
        file.seek(SeekFrom::Start(position)).map_err(io_error)?;
        let mut header = [0u8; RECORD_HEADER_LEN];
        file.read_exact(&mut header).map_err(io_error)?;
        if &header[..4] != RECORD_MAGIC
            || read_u64(&header, 4)? != expected_sequence
            || crate::rpx::crc32(&header[..20]) != read_u32(&header, 20)?
        {
            return Err(RpxError::InvalidArgument(format!(
                "journal transaction header at offset {position} is corrupt"
            )));
        }
        let payload_len = read_u32(&header, 12)? as usize;
        if payload_len == 0 || payload_len > MAX_JOURNAL_RECORD_BYTES {
            return Err(RpxError::InvalidArgument(
                "journal transaction length is invalid".into(),
            ));
        }
        let transaction_len = (RECORD_HEADER_LEN as u64)
            .checked_add(payload_len as u64)
            .and_then(|value| value.checked_add(COMMIT_FOOTER_LEN as u64))
            .ok_or_else(|| {
                RpxError::InvalidArgument("journal transaction length overflow".into())
            })?;
        if transaction_len > remaining {
            truncate_tail(file, position)?;
            break;
        }

        let mut payload = Vec::new();
        payload
            .try_reserve_exact(payload_len)
            .map_err(allocation_error)?;
        payload.resize(payload_len, 0);
        file.read_exact(&mut payload).map_err(io_error)?;
        let mut footer = [0u8; COMMIT_FOOTER_LEN];
        file.read_exact(&mut footer).map_err(io_error)?;
        let expected_payload_crc = read_u32(&header, 16)?;
        let expected_transaction_crc = transaction_crc(&header, &payload);
        if crate::rpx::crc32(&payload) != expected_payload_crc
            || &footer[..4] != COMMIT_MAGIC
            || read_u64(&footer, 4)? != expected_sequence
            || read_u32(&footer, 12)? != expected_transaction_crc
        {
            return Err(RpxError::InvalidArgument(format!(
                "journal transaction {expected_sequence} failed integrity validation"
            )));
        }
        apply(expected_sequence, &payload)?;
        position = position
            .checked_add(transaction_len)
            .ok_or_else(|| RpxError::InvalidArgument("journal offset overflow".into()))?;
        expected_sequence = expected_sequence
            .checked_add(1)
            .ok_or_else(|| RpxError::InvalidArgument("journal sequence space exhausted".into()))?;
    }
    Ok(expected_sequence)
}

fn truncate_tail(file: &mut File, valid_len: u64) -> Result<()> {
    file.set_len(valid_len).map_err(io_error)?;
    file.sync_all().map_err(io_error)
}

fn apply_delta(document: &mut Document, payload: &[u8]) -> Result<()> {
    let mut cursor = Cursor::new(payload);
    if cursor.take(8)? != DELTA_MAGIC || cursor.u16()? != DELTA_VERSION {
        return Err(RpxError::InvalidArgument(
            "journal delta header is invalid".into(),
        ));
    }
    let layer_count = cursor.u32()? as usize;
    let tile_count = cursor.u32()? as usize;
    if layer_count == 0 || layer_count > 65_535 || tile_count > MAX_JOURNAL_RECORD_BYTES / 17 {
        return Err(RpxError::InvalidArgument(
            "journal delta counts are invalid".into(),
        ));
    }
    let mut layers = Vec::new();
    layers
        .try_reserve_exact(layer_count)
        .map_err(allocation_error)?;
    let mut ids = HashSet::new();
    ids.try_reserve(layer_count).map_err(allocation_error)?;
    for expected_order in 0..layer_count {
        let id = LayerId(cursor.u64()?);
        let order = cursor.u32()? as usize;
        let flags = cursor.u8()?;
        let opacity = f32::from_bits(cursor.u32()?);
        let name_len = cursor.u16()? as usize;
        let name_bytes = cursor.take(name_len)?;
        let name = std::str::from_utf8(name_bytes).map_err(|error| {
            RpxError::InvalidArgument(format!("journal layer name is not UTF-8: {error}"))
        })?;
        if id.0 == 0
            || order != expected_order
            || flags & !0b11 != 0
            || !opacity.is_finite()
            || !(0.0..=1.0).contains(&opacity)
            || !ids.insert(id)
        {
            return Err(RpxError::InvalidArgument(
                "journal layer metadata is invalid".into(),
            ));
        }
        let mut owned_name = String::new();
        owned_name
            .try_reserve_exact(name.len())
            .map_err(allocation_error)?;
        owned_name.push_str(name);
        layers.push(DecodedLayer {
            id,
            order,
            name: owned_name,
            visible: flags & 1 != 0,
            locked: flags & 2 != 0,
            opacity,
        });
    }

    let mut tiles = Vec::new();
    tiles
        .try_reserve_exact(tile_count)
        .map_err(allocation_error)?;
    let mut seen_tiles = HashSet::new();
    seen_tiles
        .try_reserve(tile_count)
        .map_err(allocation_error)?;
    for _ in 0..tile_count {
        let layer = LayerId(cursor.u64()?);
        let coord = TileCoord::new(cursor.u32()?, cursor.u32()?);
        let operation = cursor.u8()?;
        if !ids.contains(&layer) || !seen_tiles.insert((layer, coord)) {
            return Err(RpxError::InvalidArgument(
                "journal tile change references an invalid or duplicate entry".into(),
            ));
        }
        let bytes = match operation {
            0 => None,
            1 => {
                let tile = cursor.take(TILE_BYTES)?;
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(TILE_BYTES)
                    .map_err(allocation_error)?;
                owned.extend_from_slice(tile);
                Some(owned)
            }
            _ => {
                return Err(RpxError::InvalidArgument(
                    "journal tile operation is invalid".into(),
                ));
            }
        };
        tiles.push(DecodedTile {
            layer,
            coord,
            bytes,
        });
    }
    if !cursor.is_empty() {
        return Err(RpxError::InvalidArgument(
            "journal delta contains trailing bytes".into(),
        ));
    }

    // Build and validate the complete resulting document before publication.
    let mut candidate = document.try_clone_for_recovery()?;
    let existing_ids = candidate.layer_ids().to_vec();
    for id in existing_ids {
        if !ids.contains(&id) {
            candidate.remove_layer(id)?;
        }
    }
    for layer in &layers {
        if candidate.layer(layer.id).is_none() {
            candidate.add_project_layer(
                layer.id,
                &layer.name,
                layer.visible,
                layer.locked,
                layer.opacity,
            )?;
        } else {
            candidate.rename_layer(layer.id, &layer.name)?;
            candidate.set_layer_visible(layer.id, layer.visible)?;
            candidate.set_layer_locked(layer.id, layer.locked)?;
            candidate.set_layer_opacity(layer.id, layer.opacity)?;
        }
    }
    for layer in &layers {
        candidate.move_layer(layer.id, layer.order)?;
    }
    let grid = candidate.canvas().tile_grid();
    for tile in tiles {
        if tile.coord.x >= grid.tiles_x || tile.coord.y >= grid.tiles_y {
            return Err(RpxError::InvalidArgument(
                "journal tile coordinate is outside the canvas".into(),
            ));
        }
        let store = candidate
            .layer_store_mut(tile.layer)
            .ok_or_else(|| RpxError::InvalidArgument("journal tile layer is missing".into()))?;
        let removed = store.remove(tile.coord);
        match tile.bytes {
            Some(bytes) => candidate.insert_project_tile(tile.layer, tile.coord, &bytes)?,
            None if removed.is_some() => {}
            None => {
                return Err(RpxError::InvalidArgument(
                    "journal deletes a tile that is not present".into(),
                ));
            }
        }
    }
    *document = candidate;
    Ok(())
}

struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| RpxError::InvalidArgument("journal delta offset overflow".into()))?;
        if end > self.bytes.len() {
            return Err(RpxError::InvalidArgument(
                "journal delta is truncated".into(),
            ));
        }
        let slice = &self.bytes[self.position..end];
        self.position = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        read_u16(self.take(2)?, 0)
    }
    fn u32(&mut self) -> Result<u32> {
        read_u32(self.take(4)?, 0)
    }
    fn u64(&mut self) -> Result<u64> {
        read_u64(self.take(8)?, 0)
    }
    fn is_empty(&self) -> bool {
        self.position == self.bytes.len()
    }
}

fn fingerprint(path: &Path) -> Result<(u64, u32)> {
    let mut file = File::open(path).map_err(io_error)?;
    let length = file.metadata().map_err(io_error)?.len();
    let checksum = crate::rpx::crc32_file(&mut file, 0, length)?;
    Ok((length, checksum))
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

fn sync_directory(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(io_error)
}

fn allocation_error(error: std::collections::TryReserveError) -> RpxError {
    RpxError::Internal(format!("unable to reserve journal memory: {error}"))
}

fn io_error(error: std::io::Error) -> RpxError {
    RpxError::Io(error.to_string())
}

fn record_limit_error(requested_bytes: usize) -> RpxError {
    RpxError::ResourceLimit {
        requested_bytes,
        budget_bytes: MAX_JOURNAL_RECORD_BYTES,
    }
}

fn put_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn put_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn put_u64(output: &mut Vec<u8>, value: u64) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16> {
    let value = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| RpxError::InvalidArgument("journal field is truncated".into()))?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}
fn read_u32(bytes: &[u8], offset: usize) -> Result<u32> {
    let value = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| RpxError::InvalidArgument("journal field is truncated".into()))?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}
fn read_u64(bytes: &[u8], offset: usize) -> Result<u64> {
    let value = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| RpxError::InvalidArgument("journal field is truncated".into()))?;
    Ok(u64::from_le_bytes([
        value[0], value[1], value[2], value[3], value[4], value[5], value[6], value[7],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{CanvasSize, DocumentMode};
    use core_raster::TileMemoryBudget;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn paths(label: &str) -> (PathBuf, PathBuf, PathBuf) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("dzp-wal-{label}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        (
            directory.clone(),
            directory.join("base.rpx"),
            directory.join("document.wal"),
        )
    }

    fn base_document() -> Document {
        let mut document = Document::new(
            "wal-test",
            DocumentMode::Raster,
            CanvasSize::new(768, 512).unwrap(),
        )
        .unwrap();
        document.add_layer("Background").unwrap();
        document.add_layer("Ink").unwrap();
        document
    }

    #[test]
    fn replays_incremental_tiles_and_layer_metadata_from_checkpoint() {
        let (directory, base, wal) = paths("replay");
        let mut document = base_document();
        crate::rpx::save_document(&document, &base).unwrap();
        let before = RecoverySnapshot::capture(&document).unwrap();
        let ink = document.layer_ids()[1];
        document.set_pixel(ink.0, 270, 40, 0x80ff_0000).unwrap();
        document.rename_layer(ink, "Lines").unwrap();
        document.set_layer_opacity(ink, 0.65).unwrap();
        document.move_layer(ink, 0).unwrap();
        let after = RecoverySnapshot::capture(&document).unwrap();
        let delta = before.encode_delta(&after).unwrap().unwrap();

        RecoveryJournal::reset(&wal, &base, 41).unwrap();
        assert_eq!(RecoveryJournal::append(&wal, 41, &delta).unwrap(), 1);
        let mut restored =
            crate::rpx::load_document(&base, Arc::new(TileMemoryBudget::new(8 * TILE_BYTES)))
                .unwrap();
        assert_eq!(
            RecoveryJournal::replay(&wal, &base, 41, &mut restored).unwrap(),
            1
        );
        let restored_ink = restored.layer_ids()[0];
        assert_eq!(restored_ink, ink);
        assert_eq!(restored.layer(ink).unwrap().name, "Lines");
        assert_eq!(restored.layer(ink).unwrap().opacity, 0.65);
        assert_eq!(
            restored.layer_store(ink).unwrap().pixel(270, 40),
            document.layer_store(ink).unwrap().pixel(270, 40)
        );

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn incomplete_tail_is_truncated_but_previous_transactions_replay() {
        let (directory, base, wal) = paths("torn-tail");
        let mut document = base_document();
        crate::rpx::save_document(&document, &base).unwrap();
        let before = RecoverySnapshot::capture(&document).unwrap();
        let id = document.layer_ids()[0];
        document.set_pixel(id.0, 10, 12, 0xffff_0000).unwrap();
        let after = RecoverySnapshot::capture(&document).unwrap();
        let delta = before.encode_delta(&after).unwrap().unwrap();
        RecoveryJournal::reset(&wal, &base, 42).unwrap();
        RecoveryJournal::append(&wal, 42, &delta).unwrap();
        let valid_length = fs::metadata(&wal).unwrap().len();
        let mut file = OpenOptions::new().append(true).open(&wal).unwrap();
        file.write_all(b"TXN").unwrap();
        file.sync_all().unwrap();
        let mut restored =
            crate::rpx::load_document(&base, Arc::new(TileMemoryBudget::new(8 * TILE_BYTES)))
                .unwrap();
        assert_eq!(
            RecoveryJournal::replay(&wal, &base, 42, &mut restored).unwrap(),
            1
        );
        assert_eq!(fs::metadata(&wal).unwrap().len(), valid_length);
        assert_eq!(
            restored.layer_store(id).unwrap().pixel(10, 12),
            document.layer_store(id).unwrap().pixel(10, 12)
        );
        fs::remove_dir_all(directory).unwrap();
    }


    #[test]
    fn every_truncated_record_section_preserves_the_last_committed_transaction() {
        let (directory, base, wal) = paths("torn-record-sections");
        let mut document = base_document();
        crate::rpx::save_document(&document, &base).unwrap();
        let layer = document.layer_ids()[0];

        let initial = RecoverySnapshot::capture(&document).unwrap();
        document.set_pixel(layer.0, 10, 12, 0xffff_0000).unwrap();
        let committed_snapshot = RecoverySnapshot::capture(&document).unwrap();
        let committed_delta = initial
            .encode_delta(&committed_snapshot)
            .unwrap()
            .unwrap();

        document.set_pixel(layer.0, 300, 12, 0xff00_ff00).unwrap();
        let uncommitted_snapshot = RecoverySnapshot::capture(&document).unwrap();
        let uncommitted_delta = committed_snapshot
            .encode_delta(&uncommitted_snapshot)
            .unwrap()
            .unwrap();

        RecoveryJournal::reset(&wal, &base, 45).unwrap();
        assert_eq!(
            RecoveryJournal::append(&wal, 45, &committed_delta).unwrap(),
            1
        );
        let committed_journal = fs::read(&wal).unwrap();

        let record_header = encode_record_header(2, &uncommitted_delta);
        let mut record_footer = Vec::with_capacity(COMMIT_FOOTER_LEN);
        record_footer.extend_from_slice(COMMIT_MAGIC);
        put_u64(&mut record_footer, 2);
        put_u32(
            &mut record_footer,
            transaction_crc(&record_header, &uncommitted_delta),
        );

        let mut uncommitted_record = Vec::new();
        uncommitted_record.extend_from_slice(&record_header);
        uncommitted_record.extend_from_slice(&uncommitted_delta);
        uncommitted_record.extend_from_slice(&record_footer);

        let truncated_lengths = [
            3,
            RECORD_HEADER_LEN + uncommitted_delta.len() / 2,
            RECORD_HEADER_LEN + uncommitted_delta.len() + COMMIT_FOOTER_LEN / 2,
        ];

        for truncated_length in truncated_lengths {
            let mut journal_bytes = committed_journal.clone();
            journal_bytes.extend_from_slice(&uncommitted_record[..truncated_length]);
            fs::write(&wal, journal_bytes).unwrap();

            let mut restored = crate::rpx::load_document(
                &base,
                Arc::new(TileMemoryBudget::new(8 * TILE_BYTES)),
            )
            .unwrap();
            assert_eq!(
                RecoveryJournal::replay(&wal, &base, 45, &mut restored).unwrap(),
                1
            );
            assert_eq!(
                fs::metadata(&wal).unwrap().len(),
                committed_journal.len(),
                "replay must truncate an uncommitted header, payload or footer"
            );
            let restored_store = restored.layer_store(layer).unwrap();
            assert_eq!(
                restored_store.pixel(10, 12),
                document.layer_store(layer).unwrap().pixel(10, 12)
            );
            assert_eq!(
                restored_store.pixel(300, 12),
                [0, 0, 0, 0],
                "an incomplete second transaction must never be published"
            );
        }

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn complete_transaction_with_corrupt_payload_is_rejected() {
        let (directory, base, wal) = paths("crc");
        let document = base_document();
        crate::rpx::save_document(&document, &base).unwrap();
        RecoveryJournal::reset(&wal, &base, 43).unwrap();
        RecoveryJournal::append(&wal, 43, b"test").unwrap();
        let mut bytes = fs::read(&wal).unwrap();
        let last = bytes.len() - COMMIT_FOOTER_LEN - 1;
        bytes[last] ^= 0x80;
        fs::write(&wal, bytes).unwrap();
        let mut restored =
            crate::rpx::load_document(&base, Arc::new(TileMemoryBudget::new(8 * TILE_BYTES)))
                .unwrap();
        assert!(RecoveryJournal::replay(&wal, &base, 43, &mut restored).is_err());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn journal_is_bound_to_document_and_checkpoint_identity() {
        let (directory, base, wal) = paths("fingerprint");
        let document = base_document();
        crate::rpx::save_document(&document, &base).unwrap();
        RecoveryJournal::reset(&wal, &base, 44).unwrap();
        assert!(RecoveryJournal::matches_base(&wal, &base, 44).unwrap());
        assert!(!RecoveryJournal::matches_base(&wal, &base, 45).unwrap());
        fs::write(&base, b"replaced checkpoint").unwrap();
        assert!(!RecoveryJournal::matches_base(&wal, &base, 44).unwrap());
        fs::remove_dir_all(directory).unwrap();
    }
}
