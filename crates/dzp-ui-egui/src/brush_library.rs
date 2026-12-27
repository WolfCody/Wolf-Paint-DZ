//! Small, offline brush-library state, independent of egui and Android.
use core_brush::{BUILTIN_BRUSH_PRESETS, BrushPreset};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

const HEADER: &str = "DZP_BRUSH_LIBRARY_V1";
const MAX_BYTES: u64 = 16 * 1024;
const RECENT_LIMIT: usize = 24;

pub(crate) const CATEGORIES: [&str; 9] = [
    "All",
    "Pen",
    "Pencil",
    "Airbrush",
    "Paint & Mix",
    "Marker",
    "Ink",
    "Texture",
    "Special",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    All,
    Recent,
    Favorites,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BrushLibrary {
    favorites: Vec<usize>,
    recent: Vec<usize>,
}

impl BrushLibrary {
    pub(crate) fn is_favorite(&self, index: usize) -> bool {
        self.favorites.contains(&index)
    }

    pub(crate) fn toggle_favorite(&mut self, index: usize) {
        if index >= BUILTIN_BRUSH_PRESETS.len() {
            return;
        }
        if self.is_favorite(index) {
            self.favorites.retain(|item| *item != index);
        } else {
            self.favorites.push(index);
        }
    }

    pub(crate) fn record_selection(&mut self, index: usize) {
        if index >= BUILTIN_BRUSH_PRESETS.len() {
            return;
        }
        self.recent.retain(|item| *item != index);
        self.recent.insert(0, index);
        self.recent.truncate(RECENT_LIMIT);
    }

    pub(crate) fn visible(&self, scope: Scope, category: usize, query: &str) -> Vec<usize> {
        let category = CATEGORIES.get(category).copied().unwrap_or("All");
        let query = query.to_lowercase();
        let matches = |index: &usize| {
            let preset = &BUILTIN_BRUSH_PRESETS[*index];
            let text =
                format!("{} {} {:?}", preset.name, preset.category, preset.tip).to_lowercase();
            (scope != Scope::All || category == "All" || preset.category == category)
                && query.split_whitespace().all(|word| text.contains(word))
        };
        match scope {
            Scope::All => (0..BUILTIN_BRUSH_PRESETS.len()).filter(matches).collect(),
            Scope::Recent => self.recent.iter().copied().filter(matches).collect(),
            Scope::Favorites => self.favorites.iter().copied().filter(matches).collect(),
        }
    }

    pub(crate) fn load(path: &Path) -> Self {
        let Ok(file) = File::open(path) else {
            return Self::default();
        };
        let mut contents = String::new();
        if file
            .take(MAX_BYTES + 1)
            .read_to_string(&mut contents)
            .is_err()
            || contents.len() as u64 > MAX_BYTES
        {
            return Self::default();
        }
        Self::decode(&contents)
    }

    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        let temporary = path.with_extension("tmp");
        let result = (|| {
            let mut file = File::create(&temporary)?;
            file.write_all(self.encode().as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    // Persist names and categories rather than array offsets so adding/reordering
    // built-in recipes does not silently change the user's favorite brushes.
    fn encode(&self) -> String {
        use std::fmt::Write as _;
        let mut output = format!("{HEADER}\n");
        for (tag, indices) in [("favorite", &self.favorites), ("recent", &self.recent)] {
            for index in indices {
                let preset = &BUILTIN_BRUSH_PRESETS[*index];
                let _ = writeln!(output, "{tag}\t{}\t{}", preset.category, preset.name);
            }
        }
        output
    }

    fn decode(contents: &str) -> Self {
        let mut lines = contents.lines();
        let mut library = Self::default();
        if lines.next() != Some(HEADER) {
            return library;
        }
        for line in lines {
            let mut fields = line.split('\t');
            let (Some(tag), Some(category), Some(name), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let Some(index) = BUILTIN_BRUSH_PRESETS
                .iter()
                .position(|preset: &BrushPreset| {
                    preset.category == category && preset.name == name
                })
            else {
                continue;
            };
            match tag {
                "favorite" if !library.favorites.contains(&index) => {
                    library.favorites.push(index);
                }
                "recent"
                    if library.recent.len() < RECENT_LIMIT && !library.recent.contains(&index) =>
                {
                    library.recent.push(index);
                }
                _ => {}
            }
        }
        library
    }
}

/// Keep fsync off the drawing thread. One writer owns the temporary file
/// and collapses queued selections into the newest complete snapshot.
pub(crate) struct LibraryWriter {
    snapshots: std::sync::mpsc::Sender<BrushLibrary>,
    errors: std::sync::mpsc::Receiver<io::Error>,
}
impl LibraryWriter {
    pub(crate) fn start(
        path: std::path::PathBuf,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (snapshots, rx) = std::sync::mpsc::channel::<BrushLibrary>();
        let (tx, errors) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("dzp-brush-library".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let latest = rx.try_iter().last().unwrap_or(first);
                    if let Err(e) = latest.save(&path) {
                        if tx.send(e).is_err() {
                            break;
                        }
                        wake();
                    }
                }
            })?;
        Ok(Self { snapshots, errors })
    }
    pub(crate) fn queue(&self, library: &BrushLibrary) -> io::Result<()> {
        self.snapshots
            .send(library.clone())
            .map_err(|_| io::Error::other("Brush library worker stopped"))
    }
    pub(crate) fn take_error(&self) -> Option<io::Error> {
        self.errors.try_iter().last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_words_and_category_without_case_sensitivity() {
        let library = BrushLibrary::default();
        let matches = library.visible(Scope::All, 0, "  SOFT pen  ");
        assert!(!matches.is_empty());
        assert!(matches.iter().all(|index| {
            let preset = &BUILTIN_BRUSH_PRESETS[*index];
            format!("{} {}", preset.name, preset.category)
                .to_lowercase()
                .contains("soft")
        }));
        assert!(library.visible(Scope::All, 2, "dip pen").is_empty());
        assert_eq!(
            library.visible(Scope::All, 0, "").len(),
            BUILTIN_BRUSH_PRESETS.len()
        );
    }

    #[test]
    fn recent_is_unique_bounded_and_most_recent_first() {
        let mut library = BrushLibrary::default();
        for index in 0..BUILTIN_BRUSH_PRESETS.len() {
            library.record_selection(index);
        }
        library.record_selection(0);
        library.record_selection(usize::MAX);
        let recent = library.visible(Scope::Recent, 0, "");
        assert_eq!(recent.len(), RECENT_LIMIT);
        assert_eq!(recent[0], 0);
        assert_eq!(recent[1], BUILTIN_BRUSH_PRESETS.len() - 1);
    }

    #[test]
    fn saved_library_preserves_order_and_ignores_unknown_or_duplicate_names() {
        let mut library = BrushLibrary::default();
        library.toggle_favorite(2);
        library.toggle_favorite(1);
        library.record_selection(3);
        library.record_selection(2);
        let mut encoded = library.encode();
        encoded.push_str("favorite\tUnknown\tMissing\n");
        encoded.push_str("favorite\tPen\tG-Pen\n");
        assert_eq!(BrushLibrary::decode(&encoded), library);
        assert_eq!(BrushLibrary::decode("invalid"), BrushLibrary::default());
        library.toggle_favorite(2);
        assert_eq!(library.visible(Scope::Favorites, 0, ""), vec![1]);
    }

    #[test]
    fn selection_bursts_persist_the_last_snapshot() {
        let path = std::env::temp_dir().join(format!("dzp-burst-{}.txt", std::process::id()));
        let writer = LibraryWriter::start(path.clone(), || {}).unwrap();
        let mut library = BrushLibrary::default();
        for index in 0..50 {
            library.record_selection(index);
            writer.queue(&library).unwrap();
        }
        assert!(writer.take_error().is_none());
        let LibraryWriter { snapshots, errors } = writer;
        drop(snapshots);
        assert!(matches!(
            errors.recv_timeout(std::time::Duration::from_secs(5)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(BrushLibrary::load(&path), library);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn library_saves_and_loads_without_touching_project_files() {
        let path = std::env::temp_dir().join(format!(
            "dzp-brush-library-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut library = BrushLibrary::default();
        library.toggle_favorite(0);
        library.record_selection(1);
        library.save(&path).unwrap();
        assert_eq!(BrushLibrary::load(&path), library);
        fs::write(&path, "x".repeat(MAX_BYTES as usize + 1)).unwrap();
        assert_eq!(BrushLibrary::load(&path), BrushLibrary::default());
        fs::remove_file(path).unwrap();
    }
}
