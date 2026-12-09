//! App-private project persistence dialogs and autosave scheduling.

use super::*;
use std::path::Path;

impl DzpApp {
    pub(super) fn process_autosave(&mut self, context: &egui::Context) {
        if let Err(error) = self.runtime.autosave_if_due() {
            self.last_error = Some(format!("Autosave failed: {error}"));
        }
        if let Some(warning) = self.runtime.take_persistence_warning() {
            self.last_error = Some(warning);
        }
        if self.runtime.take_history_warning() {
            self.last_status = Some(
                "Stroke saved, but Undo/Redo history was cleared because the history memory limit was reached.".to_owned(),
            );
        }
        if let Some(delay) = self.runtime.autosave_delay() {
            context.request_repaint_after(delay.max(std::time::Duration::from_millis(16)));
        }
    }

    pub(super) fn render_save_dialog(&mut self, context: &egui::Context) {
        if !self.show_save_dialog {
            return;
        }

        let mut window_open = self.show_save_dialog;
        let mut save_requested = false;
        let mut cancel_requested = false;
        egui::Window::new("Save project")
            .id(egui::Id::unique("dzp-save-project-dialog"))
            .collapsible(false)
            .resizable(false)
            .open(&mut window_open)
            .show(context, |ui| {
                ui.label("Project filename (saved as .rpx)");
                ui.text_edit_singleline(&mut self.save_file_name);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_requested = true;
                    }
                });
            });
        self.show_save_dialog = window_open && !cancel_requested;

        if !save_requested {
            return;
        }

        let stem = safe_project_stem(&self.save_file_name);
        let destination = self.project_dir.join(format!("{stem}.rpx"));
        let handle = self.runtime.active_document_handle().raw();
        let is_current_file = self
            .project_paths
            .get(&handle)
            .is_some_and(|current| current == &destination);
        if destination.exists() && !is_current_file {
            self.last_error =
                Some("A saved project already uses that filename. Choose another name.".to_owned());
            self.show_save_dialog = true;
            return;
        }

        match self.runtime.save_active_document_rpx(&destination) {
            Ok(()) => {
                self.project_paths.insert(handle, destination);
                self.thumbnail_cache.clear();
                self.last_error = None;
                self.show_save_dialog = false;
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                self.show_save_dialog = true;
            }
        }
    }

    pub(super) fn show_saved_projects_window(&mut self, context: &egui::Context) {
        if !self.show_saved_projects {
            return;
        }

        let projects = match list_saved_projects(&self.project_dir, &self.legacy_project_dir) {
            Ok(projects) => projects,
            Err(error) => {
                self.last_error = Some(format!("Unable to list saved projects: {error}"));
                Vec::new()
            }
        };
        let mut window_open = self.show_saved_projects;
        let mut selected_project = None;
        let mut open_from_device = false;

        egui::Window::new("Saved .rpx projects")
            .id(egui::Id::unique("dzp-saved-projects-window"))
            .collapsible(false)
            .resizable(true)
            .default_width(360.0)
            .open(&mut window_open)
            .show(context, |ui| {
                if ui
                    .add_enabled(
                        !self.file_transfer_in_progress,
                        egui::Button::new("Open .rpx from device…"),
                    )
                    .clicked()
                {
                    open_from_device = true;
                }
                ui.separator();
                if projects.is_empty() {
                    ui.label("No saved projects yet. Save a canvas from the editor.");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for project in &projects {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.strong(&project.name);
                                        ui.label(format!(
                                            "{} KiB",
                                            project.size_bytes.div_ceil(1024)
                                        ));
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button("Open").clicked() {
                                                selected_project = Some(project.path.clone());
                                            }
                                        },
                                    );
                                });
                                ui.separator();
                            }
                        });
                }
            });
        self.show_saved_projects = window_open;
        if open_from_device {
            self.show_saved_projects = false;
            self.begin_open_project_from_device();
        }

        if let Some(path) = selected_project {
            match self.runtime.open_document_rpx(&path) {
                Ok(handle) => {
                    self.project_paths.insert(handle.raw(), path);
                    self.thumbnail_cache.clear();
                    self.last_error = None;
                    self.show_saved_projects = false;
                    self.screen = AppScreen::Editor;
                }
                Err(error) => {
                    self.last_error = Some(format!("Unable to open RPX project: {error}"));
                }
            }
        }
    }
}

const MAX_SAVED_PROJECTS: usize = 64;
const MAX_PROJECT_DIRECTORY_ENTRIES_TO_SCAN: usize = 512;
const SAF_RPX_STAGING_NAME: &str = ".dzp-saf-export.rpx";
const SAF_PNG_STAGING_NAME: &str = ".dzp-saf-export.png";
const SAF_JPEG_STAGING_NAME: &str = ".dzp-saf-export.jpg";
const SAF_WEBP_STAGING_NAME: &str = ".dzp-saf-export.webp";

#[derive(Debug, Clone)]
struct SavedProject {
    path: PathBuf,
    name: String,
    size_bytes: u64,
}

fn is_internal_project_snapshot_name(stem: &str) -> bool {
    stem.strip_prefix("project-")
        .and_then(|id| id.parse::<u64>().ok())
        .is_some_and(|id| id > 0)
}

fn list_saved_projects(
    directory: &Path,
    legacy_internal_directory: &Path,
) -> std::io::Result<Vec<SavedProject>> {
    let mut projects = Vec::new();
    for (candidate_directory, is_legacy) in [(directory, false), (legacy_internal_directory, true)]
    {
        let entries = match std::fs::read_dir(candidate_directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };

        for entry in entries.take(MAX_PROJECT_DIRECTORY_ENTRIES_TO_SCAN) {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let path = entry.path();
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("rpx"))
            {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Untitled project")
                .to_owned();
            // Hidden staging files are transient SAF export buffers, not user projects.
            if name.starts_with('.') {
                continue;
            }
            // Older app-private saves lived beside internal project-{id}.rpx
            // recovery snapshots. Keep legacy user files visible without
            // exposing the runtime's canonical snapshots as duplicate cards.
            if is_legacy && is_internal_project_snapshot_name(&name) {
                continue;
            }
            let metadata = entry.metadata()?;
            projects.push(SavedProject {
                path,
                name,
                size_bytes: metadata.len(),
            });
        }
    }

    projects.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
    });
    projects.truncate(MAX_SAVED_PROJECTS);
    Ok(projects)
}

impl DzpApp {
    pub(super) fn saf_rpx_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_RPX_STAGING_NAME)
    }

    pub(super) fn saf_png_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_PNG_STAGING_NAME)
    }

    pub(super) fn saf_jpeg_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_JPEG_STAGING_NAME)
    }

    pub(super) fn saf_webp_staging_path(&self) -> PathBuf {
        self.project_dir.join(SAF_WEBP_STAGING_NAME)
    }

    pub(super) fn begin_open_project_from_device(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        self.last_error = None;
        self.last_status = None;
        self.file_browser = Some(FileBrowserState::new(
            FileBrowserMode::Project,
            "App Projects",
            self.project_dir.clone(),
        ));
    }

    pub(super) fn begin_import_image(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        self.last_error = None;
        self.last_status = None;
        self.file_browser = Some(FileBrowserState::new(
            FileBrowserMode::Image,
            "Pictures",
            PathBuf::from("/storage/emulated/0/Pictures"),
        ));
    }

    pub(super) fn show_file_browser_window(&mut self, context: &egui::Context) {
        let Some(browser_snapshot) = self.file_browser.clone() else {
            return;
        };

        let roots: Vec<(&'static str, PathBuf)> = match browser_snapshot.mode {
            FileBrowserMode::Project => vec![
                ("App Projects", self.project_dir.clone()),
                ("Legacy Projects", self.legacy_project_dir.clone()),
                ("Downloads", PathBuf::from("/storage/emulated/0/Download")),
                ("Documents", PathBuf::from("/storage/emulated/0/Documents")),
            ],
            FileBrowserMode::Image => vec![
                ("Pictures", PathBuf::from("/storage/emulated/0/Pictures")),
                ("DCIM", PathBuf::from("/storage/emulated/0/DCIM")),
                ("Downloads", PathBuf::from("/storage/emulated/0/Download")),
                ("App Projects", self.project_dir.clone()),
            ],
        };

        let mut entries: Vec<(bool, String, PathBuf)> = Vec::new();
        let mut directory_error = None;
        match std::fs::read_dir(&browser_snapshot.current_dir) {
            Ok(directory) => {
                for entry in directory.take(MAX_PROJECT_DIRECTORY_ENTRIES_TO_SCAN) {
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(error) => {
                            directory_error = Some(format!("Unable to read directory entry: {error}"));
                            continue;
                        }
                    };
                    let file_type = match entry.file_type() {
                        Ok(file_type) => file_type,
                        Err(error) => {
                            directory_error = Some(format!("Unable to inspect entry: {error}"));
                            continue;
                        }
                    };
                    if file_type.is_symlink() {
                        continue;
                    }
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    if file_type.is_dir() {
                        entries.push((true, name, path));
                        continue;
                    }
                    if !file_type.is_file() {
                        continue;
                    }
                    let extension = path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let accepted = match browser_snapshot.mode {
                        FileBrowserMode::Project => extension == "rpx",
                        FileBrowserMode::Image => {
                            matches!(
                                extension.as_str(),
                                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
                            )
                        }
                    };
                    if accepted {
                        entries.push((false, name, path));
                    }
                }
            }
            Err(error) => {
                directory_error = Some(format!(
                    "This folder is not accessible to DZP: {error}"
                ));
            }
        }
        entries.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.to_ascii_lowercase().cmp(&right.1.to_ascii_lowercase()))
        });

        let mut window_open = true;
        let mut close_requested = false;
        let mut go_up = None;
        let mut switch_root = None;
        let mut open_directory = None;
        let mut selected_file = None;
        let mut request_permission = false;

        egui::Window::new(match browser_snapshot.mode {
            FileBrowserMode::Project => "Open RPX project",
            FileBrowserMode::Image => "Import image",
        })
        .id(egui::Id::unique("dzp-native-file-browser"))
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(420.0, 480.0))
        .open(&mut window_open)
        .show(context, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, path) in &roots {
                    if ui
                        .selectable_label(
                            browser_snapshot.root_path == *path,
                            *label,
                        )
                        .clicked()
                    {
                        switch_root = Some(((*label).to_owned(), path.clone()));
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong(&browser_snapshot.root_label);
                if browser_snapshot.current_dir != browser_snapshot.root_path
                    && ui.button("↑ Up").clicked()
                {
                    go_up = browser_snapshot
                        .current_dir
                        .parent()
                        .filter(|parent| parent.starts_with(&browser_snapshot.root_path))
                        .map(PathBuf::from);
                }
                ui.add_space(8.0);
                ui.label(browser_snapshot.current_dir.display().to_string());
            });
            ui.separator();

            if let Some(error) = &directory_error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
                if browser_snapshot.mode == FileBrowserMode::Image
                    && (browser_snapshot.root_label == "Pictures"
                        || browser_snapshot.root_label == "DCIM")
                    && ui.button("Grant access to photos").clicked()
                {
                    request_permission = true;
                }
            }

            if entries.is_empty() && directory_error.is_none() {
                ui.label(match browser_snapshot.mode {
                    FileBrowserMode::Project => "No .rpx projects in this accessible folder.",
                    FileBrowserMode::Image => "No supported images in this accessible folder.",
                });
            }

            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (is_directory, name, path) in &entries {
                        ui.horizontal(|ui| {
                            let label = if *is_directory {
                                format!("📁 {name}")
                            } else {
                                name.clone()
                            };
                            if ui.selectable_label(false, label).clicked() {
                                if *is_directory {
                                    open_directory = Some(path.clone());
                                } else {
                                    selected_file = Some(path.clone());
                                }
                            }
                            if !is_directory
                                && ui.small_button(match browser_snapshot.mode {
                                    FileBrowserMode::Project => "Open",
                                    FileBrowserMode::Image => "Import",
                                }).clicked()
                            {
                                selected_file = Some(path.clone());
                            }
                        });
                    }
                });

            if browser_snapshot.mode == FileBrowserMode::Project
                && (browser_snapshot.root_label == "Downloads"
                    || browser_snapshot.root_label == "Documents")
            {
                ui.separator();
                ui.label("Android scoped storage may hide files created by other apps in these folders. DZP exports are saved to Download/WolfPaint.");
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    close_requested = true;
                }
            });
        });

        if close_requested || !window_open {
            self.file_browser = None;
            return;
        }
        if let Some((label, path)) = switch_root {
            if let Some(browser) = &mut self.file_browser {
                browser.root_label = label;
                browser.root_path = path.clone();
                browser.current_dir = path;
            }
        } else if let Some(path) = go_up.or(open_directory) {
            if path.starts_with(&browser_snapshot.root_path) {
                if let Some(browser) = &mut self.file_browser {
                    browser.current_dir = path;
                }
            }
        }
        if request_permission {
            storage::request_image_permission(&self.android_app);
            self.last_status = Some(
                "Android photo permission requested. Return to Pictures and reopen the folder.".to_owned(),
            );
        }
        if let Some(path) = selected_file {
            let display_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Selected file")
                .to_owned();
            match browser_snapshot.mode {
                FileBrowserMode::Project => {
                    match self.runtime.open_document_rpx(&path) {
                        Ok(handle) => {
                            self.project_paths.insert(handle.raw(), path);
                            self.thumbnail_cache.clear();
                            self.last_error = None;
                            self.last_status = Some(format!("Opened {display_name}"));
                            self.screen = AppScreen::Editor;
                            self.file_browser = None;
                        }
                        Err(error) => {
                            self.last_error = Some(format!("Unable to open RPX project: {error}"));
                        }
                    }
                }
                FileBrowserMode::Image => {
                    match image_picker::launch_local_file(
                        &self.android_app,
                        path,
                        display_name.clone(),
                    ) {
                        Ok(()) => {
                            self.file_transfer_in_progress = true;
                            self.file_browser = None;
                            self.last_error = None;
                            self.last_status = Some(format!("Importing {display_name}…"));
                        }
                        Err(error) => self.last_error = Some(error),
                    }
                }
            }
        }
    }

    fn start_media_store_export(
        &mut self,
        source_path: PathBuf,
        display_name: String,
        mime_type: &'static str,
        relative_path: &'static str,
        max_bytes: u64,
    ) {
        self.file_transfer_in_progress = true;
        self.last_error = None;
        self.last_status = Some(format!("Saving {display_name}…"));
        if let Err(error) = storage::launch_export(
            &self.android_app,
            source_path.clone(),
            display_name,
            mime_type.to_owned(),
            relative_path.to_owned(),
            max_bytes,
        ) {
            let _ = std::fs::remove_file(source_path);
            self.file_transfer_in_progress = false;
            self.last_status = None;
            self.last_error = Some(error);
        }
    }

    pub(super) fn export_active_project_to_device(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let destination = self.saf_rpx_staging_path();
        match self.runtime.save_active_document_rpx(&destination) {
            Ok(()) => {
                let filename = format!(
                    "{}.rpx",
                    safe_project_stem(&self.runtime.suggested_project_file_name())
                );
                self.start_media_store_export(
                    destination,
                    filename,
                    "application/octet-stream",
                    "Download/WolfPaint",
                    crate::saf_transfer::MAX_PROJECT_TRANSFER_BYTES,
                );
            }
            Err(error) => {
                let _ = std::fs::remove_file(destination);
                self.last_error = Some(format!("Unable to prepare RPX export: {error}"));
            }
        }
    }

    pub(super) fn export_active_canvas_as_png(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let (width, height, pixels) = match self.runtime.render_flattened_rgba() {
            Ok(image) => image,
            Err(error) => {
                self.last_error = Some(format!("Unable to render PNG export: {error}"));
                return;
            }
        };
        let destination = self.saf_png_staging_path();
        if let Err(error) = write_rgba_png_atomic(&destination, width, height, &pixels) {
            self.last_error = Some(format!("Unable to prepare PNG export: {error}"));
            return;
        }

        let filename = format!(
            "{}.png",
            safe_project_stem(&self.runtime.suggested_project_file_name())
        );
        self.start_media_store_export(
            destination,
            filename,
            "image/png",
            "Pictures/WolfPaint",
            crate::saf_transfer::MAX_RASTER_EXPORT_BYTES,
        );
    }

    pub(super) fn export_active_canvas_as_jpeg(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let (width, height, mut pixels) = match self.runtime.render_flattened_rgba() {
            Ok(image) => image,
            Err(error) => {
                self.last_error = Some(format!("Unable to render JPEG export: {error}"));
                return;
            }
        };
        let destination = self.saf_jpeg_staging_path();
        if let Err(error) = write_rgba_jpeg_atomic(&destination, width, height, &mut pixels) {
            let _ = std::fs::remove_file(destination);
            self.last_error = Some(format!("Unable to prepare JPEG export: {error}"));
            return;
        }

        let filename = format!(
            "{}.jpg",
            safe_project_stem(&self.runtime.suggested_project_file_name())
        );
        self.start_media_store_export(
            destination,
            filename,
            "image/jpeg",
            "Pictures/WolfPaint",
            crate::saf_transfer::MAX_RASTER_EXPORT_BYTES,
        );
    }

    pub(super) fn export_active_canvas_as_webp(&mut self) {
        if self.file_transfer_in_progress || self.import_preview_active {
            return;
        }
        let (width, height, mut pixels) = match self.runtime.render_flattened_rgba() {
            Ok(image) => image,
            Err(error) => {
                self.last_error = Some(format!("Unable to render WebP export: {error}"));
                return;
            }
        };
        let destination = self.saf_webp_staging_path();
        if let Err(error) = write_rgba_webp_atomic(&destination, width, height, &mut pixels) {
            let _ = std::fs::remove_file(destination);
            self.last_error = Some(format!("Unable to prepare WebP export: {error}"));
            return;
        }

        let filename = format!(
            "{}.webp",
            safe_project_stem(&self.runtime.suggested_project_file_name())
        );
        self.start_media_store_export(
            destination,
            filename,
            "image/webp",
            "Pictures/WolfPaint",
            crate::saf_transfer::MAX_RASTER_EXPORT_BYTES,
        );
    }

    pub(super) fn poll_project_file_events(&mut self) {
        if let Some(event) = storage::take_event() {
            match event {
                storage::ExportEvent::Completed {
                    display_name,
                    relative_path,
                } => {
                    self.file_transfer_in_progress = false;
                    self.last_error = None;
                    self.last_status = Some(format!("Saved to {relative_path}/{display_name}"));
                    self.thumbnail_cache.clear();
                }
                storage::ExportEvent::Failed(message) => {
                    self.file_transfer_in_progress = false;
                    self.last_error = Some(format!("MediaStore export failed: {message}"));
                    self.last_status = None;
                }
            }
        }

        let Some(event) = project_file_picker::take_event() else {
            return;
        };

        match event {
            ProjectFileEvent::Opened {
                local_path,
                display_name,
            } => {
                let opened = self.runtime.open_document_rpx(&local_path);
                let _ = std::fs::remove_file(&local_path);
                self.file_transfer_in_progress = false;
                match opened {
                    Ok(handle) => {
                        self.project_paths.remove(&handle.raw());
                        self.thumbnail_cache.clear();
                        self.last_error = None;
                        self.last_status = Some(format!("Opened {display_name}"));
                        self.screen = AppScreen::Editor;
                    }
                    Err(error) => {
                        self.last_error = Some(format!("Unable to open RPX project: {error}"));
                        self.last_status = None;
                    }
                }
            }
            ProjectFileEvent::RpxSaved { display_name } => {
                let _ = std::fs::remove_file(self.saf_rpx_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
                self.thumbnail_cache.clear();
            }
            ProjectFileEvent::PngExported { display_name } => {
                let _ = std::fs::remove_file(self.saf_png_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
            }
            ProjectFileEvent::JpegExported { display_name } => {
                let _ = std::fs::remove_file(self.saf_jpeg_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
            }
            ProjectFileEvent::WebpExported { display_name } => {
                let _ = std::fs::remove_file(self.saf_webp_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = None;
                self.last_status = Some(format!("Exported {display_name}"));
            }
            ProjectFileEvent::Failed(message) => {
                let _ = std::fs::remove_file(self.saf_rpx_staging_path());
                let _ = std::fs::remove_file(self.saf_png_staging_path());
                let _ = std::fs::remove_file(self.saf_jpeg_staging_path());
                let _ = std::fs::remove_file(self.saf_webp_staging_path());
                self.file_transfer_in_progress = false;
                self.last_error = Some(message);
                self.last_status = None;
            }
            ProjectFileEvent::Cancelled => {
                let _ = std::fs::remove_file(self.saf_rpx_staging_path());
                let _ = std::fs::remove_file(self.saf_png_staging_path());
                let _ = std::fs::remove_file(self.saf_jpeg_staging_path());
                let _ = std::fs::remove_file(self.saf_webp_staging_path());
                self.file_transfer_in_progress = false;
                self.last_status = None;
            }
        }
    }
}

const MAX_WINDOW_LAYOUT_FILE_BYTES: usize = 1024;
const WINDOW_LAYOUT_SAVE_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(500);

fn read_window_layout(path: &Path) -> std::io::Result<Option<String>> {
    use std::io::Read as _;

    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut limited = file.take((MAX_WINDOW_LAYOUT_FILE_BYTES + 1) as u64);
    let mut bytes = Vec::with_capacity(MAX_WINDOW_LAYOUT_FILE_BYTES + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_WINDOW_LAYOUT_FILE_BYTES {
        return Ok(None);
    }

    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

fn write_window_layout_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write as _;

    let temporary = path.with_extension("tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

impl DzpApp {
    pub(super) fn restore_floating_window_layout(
        &mut self,
        windows: &mut crate::floating_windows::FloatingWindowManager,
    ) {
        match read_window_layout(&self.window_layout_path) {
            Ok(Some(snapshot)) if crate::window_layout::restore(windows, &snapshot) => {
                self.window_layout_last_saved = crate::window_layout::encode(windows);
            }
            Ok(Some(_)) => {
                log::warn!("Ignoring an invalid or unsupported floating-window layout file");
                self.window_layout_last_saved = crate::window_layout::encode(windows);
            }
            Ok(None) => {
                self.window_layout_last_saved = crate::window_layout::encode(windows);
            }
            Err(error) => {
                log::warn!("Unable to read floating-window layout: {error}");
                self.window_layout_last_saved = crate::window_layout::encode(windows);
            }
        }
    }

    pub(super) fn persist_floating_window_layout(&mut self, context: &egui::Context) {
        let Some(windows) = &self.floating_windows else {
            return;
        };
        let snapshot = crate::window_layout::encode(windows);
        if snapshot == self.window_layout_last_saved {
            self.window_layout_pending = None;
            self.window_layout_dirty_since = None;
            return;
        }

        if self.window_layout_pending.as_deref() != Some(snapshot.as_str()) {
            self.window_layout_pending = Some(snapshot);
            self.window_layout_dirty_since = Some(Instant::now());
        }

        let Some(dirty_since) = self.window_layout_dirty_since else {
            return;
        };
        let elapsed = dirty_since.elapsed();
        if elapsed < WINDOW_LAYOUT_SAVE_DEBOUNCE {
            context.request_repaint_after(WINDOW_LAYOUT_SAVE_DEBOUNCE - elapsed);
            return;
        }

        let Some(snapshot) = self.window_layout_pending.clone() else {
            return;
        };
        match write_window_layout_atomic(&self.window_layout_path, &snapshot) {
            Ok(()) => {
                self.window_layout_last_saved = snapshot;
                self.window_layout_pending = None;
                self.window_layout_dirty_since = None;
            }
            Err(error) => {
                log::warn!("Unable to persist floating-window layout: {error}");
                self.window_layout_dirty_since = Some(Instant::now());
                context.request_repaint_after(WINDOW_LAYOUT_SAVE_DEBOUNCE);
            }
        }
    }
}
