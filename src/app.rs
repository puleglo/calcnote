//! App state, commands, keyboard shortcuts, saving and the screenshot option.

use crate::model::{Kind, PlotSpec, Region};
use crate::sheet_view::{self, Doc, ViewMode};
use crate::theme::Theme;
use crate::vault;
use crate::word_preview;
use eframe::egui::{self, ColorImage, Key, KeyboardShortcut, Modifiers};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
pub enum LeftTab {
    Files,
    Search,
}

#[derive(Clone, Copy, PartialEq)]
pub enum RightTab {
    Palette,
    Variables,
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultClipMode {
    Copy,
    Cut,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat { Xmcd, Docx, Pdf }

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self { Self::Xmcd => "xmcd", Self::Docx => "docx", Self::Pdf => "pdf" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Xmcd => "Mathcad 15 (.xmcd)", Self::Docx => "Word ГОСТ 7.32 (.docx)", Self::Pdf => "PDF (.pdf)" }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Cmd {
    NewSheet,
    QuickOpen,
    InsertMath,
    InsertText,
    InsertImage,
    InsertPlot,
    InsertPlot3d,
    InsertPolarPlot,
    InsertContourPlot,
    InsertVectorFieldPlot,
    InsertMatrix,
    InsertFunction,
    ImportXmcd,
    ExportXmcd,
    ExportDocx,
    ExportPdf,
    ToggleLeft,
    ToggleRight,
    SplitRight,
    ToggleTheme,
    Undo,
    Redo,
    DeleteSelected,
    CopyText,
    CopySelected,
    CutSelected,
    PasteClipboard,
    CopyAsMathcad,
    CopyAsSmath,
    ExportSelectionMathcad,
    ExportSelectionSmath,
    ToggleWordPreview,
    MoreDecimals,
    FewerDecimals,
    Recalculate,
    SeparateRegions,
    CloseTab,
    Search,
    ShowVariables,
    ShowPalette,
    ShowOutline,
    RenameSheet,
    DeleteSheet,
    SwitchVault,
    CheckUpdates,
    RegisterFileAssoc,
}

pub const COMMANDS: &[(&str, &str, Cmd)] = &[
    ("Create new worksheet", "Ctrl+N", Cmd::NewSheet),
    ("Quick switcher: open a worksheet", "Ctrl+O", Cmd::QuickOpen),
    ("Insert math", "", Cmd::InsertMath),
    ("Insert text", "\"", Cmd::InsertText),
    ("Insert Image…", "", Cmd::InsertImage),
    ("Insert X-Y graph", "Ctrl+2 / @", Cmd::InsertPlot),
    ("Insert 3D surface plot", "", Cmd::InsertPlot3d),
    ("Insert polar plot", "", Cmd::InsertPolarPlot),
    ("Insert contour plot", "", Cmd::InsertContourPlot),
    ("Insert vector field plot", "", Cmd::InsertVectorFieldPlot),
    ("Insert Matrix…", "Ctrl+M", Cmd::InsertMatrix),
    ("Insert Function (f(x))…", "Ctrl+E", Cmd::InsertFunction),
    ("Import .xmcd / .mcdx / .sm…", "", Cmd::ImportXmcd),
    ("Export as .xmcd…", "", Cmd::ExportXmcd),
    ("Export as .docx (GOST)…", "", Cmd::ExportDocx),
    ("Export as .pdf…", "", Cmd::ExportPdf),
    ("Toggle left sidebar", "Ctrl+[", Cmd::ToggleLeft),
    ("Toggle right sidebar", "Ctrl+]", Cmd::ToggleRight),
    ("Split workspace right", "", Cmd::SplitRight),
    ("Switch light / dark theme", "", Cmd::ToggleTheme),
    ("Undo", "Ctrl+Z", Cmd::Undo),
    ("Redo", "Ctrl+Y", Cmd::Redo),
    ("Delete selected region", "Del", Cmd::DeleteSelected),
    ("Copy worksheet as text", "", Cmd::CopyText),
    ("Copy selected regions", "Ctrl+C", Cmd::CopySelected),
    ("Cut selected regions", "Ctrl+X", Cmd::CutSelected),
    ("Paste from clipboard", "Ctrl+V", Cmd::PasteClipboard),
    ("Copy as Mathcad XML", "", Cmd::CopyAsMathcad),
    ("Copy as SMath XML", "", Cmd::CopyAsSmath),
    ("Export selected regions as .xmcd…", "", Cmd::ExportSelectionMathcad),
    ("Export selected regions as .sm…", "", Cmd::ExportSelectionSmath),
    ("Toggle Word Report Preview", "Ctrl+Shift+P", Cmd::ToggleWordPreview),
    ("Show more decimal places", "", Cmd::MoreDecimals),
    ("Show fewer decimal places", "", Cmd::FewerDecimals),
    ("Recalculate worksheet", "F9", Cmd::Recalculate),
    ("Separate overlapping regions", "", Cmd::SeparateRegions),
    ("Close current tab", "Ctrl+W", Cmd::CloseTab),
    ("Search in all worksheets", "Ctrl+Shift+F", Cmd::Search),
    ("Show variables", "", Cmd::ShowVariables),
    ("Show math palette", "", Cmd::ShowPalette),
    ("Show outline", "", Cmd::ShowOutline),
    ("Rename worksheet", "", Cmd::RenameSheet),
    ("Delete worksheet", "", Cmd::DeleteSheet),
    ("Open another vault…", "", Cmd::SwitchVault),
    ("Check for updates…", "", Cmd::CheckUpdates),
    ("Register .calc file association (Windows)", "", Cmd::RegisterFileAssoc),
];

pub struct App {
    pub vault: PathBuf,
    pub files: Vec<PathBuf>,
    pub docs: Vec<Doc>,
    pub active: usize,
    /// Indices into `docs` currently shown side-by-side (empty = single-pane mode).
    pub split_panes: Vec<usize>,
    /// Which pane in `split_panes` has focus.
    pub active_pane: usize,
    pub theme: Theme,
    pub theme_dirty: bool,
    pub left_open: bool,
    pub right_open: bool,
    pub left_tab: LeftTab,
    pub right_tab: RightTab,
    pub cmd_open: bool,
    pub cmd_files: bool,
    pub cmd_query: String,
    pub cmd_index: usize,
    pub search: String,
    pub rename: Option<(PathBuf, String)>,
    pub matrix_dialog: Option<(String, String, bool)>,
    pub func_dialog: bool,
    pub func_dialog_focus: bool,
    pub func_search: String,
    pub func_category: String,
    pub func_selected: usize,
    pub export_dialog: bool,
    pub export_format: ExportFormat,
    pub export_split_range_eval: bool,
    pub export_gost_style: bool,
    pub export_include_plots: bool,
    pub region_clipboard: Option<(String, Vec<Region>)>,
    plain_paste_requested: Option<f64>,
    pub vault_focus: bool,
    pub vault_selected: HashSet<PathBuf>,
    pub vault_anchor: Option<PathBuf>,
    pub vault_clipboard: Option<(VaultClipMode, Vec<PathBuf>)>,
    pub vault_target_dir: PathBuf,
    pub vault_confirm_delete: Option<Vec<PathBuf>>,
    pub vault_panel_rect: Option<egui::Rect>,
    pub vault_registry: vault::VaultRegistry,
    pub vault_dialog: bool,
    pub new_vault_name: String,
    pub new_vault_parent: PathBuf,
    pub new_vault_seed: bool,
    pub update_state: Arc<Mutex<crate::updater::UpdateState>>,
    pub update_dialog: bool,
    pub update_prompted: bool,
    pub dragging_files: Vec<PathBuf>,
    pub collapsed: HashSet<PathBuf>,
    pub pending_insert: Option<String>,
    pub toast: Option<(String, f64)>,
    shot: Option<PathBuf>,
    frames: u32,
    shot_buf: Arc<Mutex<Option<Arc<ColorImage>>>>,
    last_disk_poll: std::time::Instant,
}

fn install_fonts(ctx: &egui::Context) {
    // Add system fonts with wide Cyrillic, Greek, and math symbol coverage as fallbacks.
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansMath-Regular.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut added = false;
    for (i, p) in candidates.iter().enumerate() {
        if let Ok(bytes) = std::fs::read(p) {
            let name = format!("fallback{i}");
            fonts.font_data.insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.clone());
            }
            added = true;
        }
    }
    for (name, candidates) in [
        ("report-serif", ["C:\\Windows\\Fonts\\times.ttf", "/usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf", "/System/Library/Fonts/Supplemental/Times New Roman.ttf"]),
        ("report-serif-bold", ["C:\\Windows\\Fonts\\timesbd.ttf", "/usr/share/fonts/truetype/liberation2/LiberationSerif-Bold.ttf", "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf"]),
    ] {
        if let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
            let mut family = vec![name.into()];
            family.extend(fonts.families[&egui::FontFamily::Proportional].iter().cloned());
            fonts.families.insert(egui::FontFamily::Name(name.into()), family);
            added = true;
        }
    }
    if added {
        ctx.set_fonts(fonts);
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, vault: PathBuf, shot: Option<PathBuf>, open_files: Vec<PathBuf>) -> App {
        install_fonts(&cc.egui_ctx);
        let files = vault::list(&vault);
        let mut vault_registry = if cfg!(test) || shot.is_some() {
            vault::VaultRegistry::default()
        } else {
            vault::load_registry()
        };
        vault::register_vault_in(&mut vault_registry, &vault);
        let new_vault_parent = vault
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| {
                vault::default_vault()
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."))
            });
        let update_state = Arc::new(Mutex::new(crate::updater::UpdateState::Idle));
        if !cfg!(test) && shot.is_none() {
            crate::updater::spawn_check(update_state.clone(), cc.egui_ctx.clone());
        }
        let mut app = App {
            vault,
            files,
            docs: vec![],
            active: 0,
            split_panes: vec![],
            active_pane: 0,
            theme: Theme::dark(),
            theme_dirty: true,
            left_open: true,
            right_open: true,
            left_tab: LeftTab::Files,
            right_tab: RightTab::Palette,
            cmd_open: false,
            cmd_files: false,
            cmd_query: String::new(),
            cmd_index: 0,
            search: String::new(),
            rename: None,
            matrix_dialog: None,
            func_dialog: false,
            func_dialog_focus: false,
            func_search: String::new(),
            func_category: "All".into(),
            func_selected: 0,
            export_dialog: false,
            export_format: ExportFormat::Xmcd,
            export_split_range_eval: true,
            export_gost_style: true,
            export_include_plots: true,
            region_clipboard: None,
            plain_paste_requested: None,
            vault_focus: false,
            vault_selected: HashSet::new(),
            vault_anchor: None,
            vault_clipboard: None,
            vault_target_dir: PathBuf::new(),
            vault_confirm_delete: None,
            vault_panel_rect: None,
            vault_registry,
            vault_dialog: false,
            new_vault_name: String::new(),
            new_vault_parent,
            new_vault_seed: true,
            update_state,
            update_dialog: false,
            update_prompted: false,
            dragging_files: Vec::new(),
            collapsed: HashSet::new(),
            pending_insert: None,
            toast: None,
            shot,
            frames: 0,
            shot_buf: Arc::new(Mutex::new(None)),
            last_disk_poll: std::time::Instant::now(),
        };
        let start = PathBuf::from(format!("Getting started.{}", vault::EXT));
        if app.shot.is_some() {
            app.open(&PathBuf::from(format!("Physics/Projectile motion.{}", vault::EXT)));
        }
        for path in open_files {
            app.open_external_path(&path);
        }
        if app.docs.is_empty() {
            if app.files.contains(&start) {
                app.open(&start);
            } else if let Some(f) = app.files.first().cloned() {
                app.open(&f);
            }
        }
        app
    }

    pub fn doc(&mut self) -> Option<&mut Doc> {
        self.docs.get_mut(self.active)
    }

    pub fn refresh_files(&mut self) {
        self.files = vault::list(&self.vault);
        self.vault_selected.retain(|p| self.files.contains(p));
    }

    pub fn switch_vault(&mut self, new_vault: PathBuf, seed_samples: bool) -> bool {
        if new_vault.as_os_str().is_empty() {
            return false;
        }
        if vault::same_vault_path(&self.vault, &new_vault) {
            self.vault_dialog = false;
            return true;
        }
        // Save any unsaved worksheets before switching so no edits are lost.
        for i in 0..self.docs.len() {
            if self.docs[i].needs_save && !self.save_doc(i) {
                return false;
            }
        }
        if let Err(e) = std::fs::create_dir_all(&new_vault) {
            self.notify(format!("Couldn't open vault: {e}"));
            return false;
        }
        if seed_samples {
            vault::seed(&new_vault);
        }
        self.vault = new_vault.clone();
        if cfg!(test) || self.shot.is_some() {
            vault::register_vault_in(&mut self.vault_registry, &self.vault);
        } else {
            self.vault_registry = vault::register_vault(&self.vault);
        }
        if let Some(parent) = self.vault.parent().filter(|p| !p.as_os_str().is_empty()) {
            self.new_vault_parent = parent.to_path_buf();
        }
        self.docs.clear();
        self.active = 0;
        self.split_panes.clear();
        self.active_pane = 0;
        self.vault_selected.clear();
        self.vault_anchor = None;
        self.vault_clipboard = None;
        self.vault_target_dir = PathBuf::new();
        self.vault_confirm_delete = None;
        self.dragging_files.clear();
        self.collapsed.clear();
        self.rename = None;
        self.search.clear();
        self.vault_dialog = false;
        self.files = vault::list(&self.vault);
        let start = PathBuf::from(format!("Getting started.{}", vault::EXT));
        if self.files.contains(&start) {
            self.open(&start);
        } else if let Some(f) = self.files.first().cloned() {
            self.open(&f);
        }
        self.notify(format!("Switched to vault “{}”", vault::vault_name(&self.vault)));
        true
    }

    pub fn remove_recent_vault(&mut self, path: &Path) {
        if self.vault_registry.recent.len() <= 1 {
            self.notify("Open or create another vault before removing the last one");
            return;
        }
        if vault::same_vault_path(&self.vault, path) {
            let Some(next) = self
                .vault_registry
                .recent
                .iter()
                .find(|p| !vault::same_vault_path(p, path))
                .cloned()
            else {
                return;
            };
            if !self.switch_vault(next, false) {
                return;
            }
        }
        if cfg!(test) || self.shot.is_some() {
            vault::remove_from_registry_in(&mut self.vault_registry, path);
        } else {
            self.vault_registry = vault::remove_from_registry(path);
        }
    }

    pub fn activate_doc(&mut self, idx: usize) {
        if idx >= self.docs.len() {
            return;
        }
        self.active = idx;
        if !self.split_panes.is_empty() {
            // If this document is already open in another split pane, focus that pane instead of duplicating it.
            if let Some(existing) = self.split_panes.iter().position(|&d| d == idx) {
                self.active_pane = existing;
                return;
            }
            let p = self.active_pane.min(self.split_panes.len() - 1);
            self.active_pane = p;
            self.split_panes[p] = idx;
        }
    }

    pub fn split_right(&mut self, target_doc: Option<usize>) {
        if self.docs.is_empty() {
            return;
        }
        if self.split_panes.is_empty() {
            if target_doc == Some(self.active) {
                self.notify("This worksheet is already open in the current pane");
                return;
            }
            self.split_panes.push(self.active);
            self.active_pane = 0;
        }
        let next_idx = if let Some(t) = target_doc.filter(|&i| i < self.docs.len()) {
            if let Some(existing) = self.split_panes.iter().position(|&d| d == t) {
                self.active_pane = existing;
                self.active = t;
                self.notify("This worksheet is already open in a split pane");
                return;
            }
            t
        } else if let Some(other) = (0..self.docs.len()).find(|i| !self.split_panes.contains(i)) {
            other
        } else if let Some(next_file) = self
            .files
            .iter()
            .find(|f| !self.docs.iter().any(|d| &d.rel == *f))
            .cloned()
        {
            let full = self.vault.join(&next_file);
            if let Ok(sheet) = vault::load(&full) {
                let mut doc = Doc::new(next_file, sheet);
                doc.disk_mtime = std::fs::metadata(&full).and_then(|m| m.modified()).ok();
                self.docs.push(doc);
                self.docs.len() - 1
            } else {
                // Fallback: create a new untitled worksheet so we never duplicate an open pane.
                let rel = vault::unique_path(&self.vault, Path::new(""), "Untitled");
                let mut sheet = crate::model::Sheet::default();
                sheet.add(Kind::Text, 40.0, 24.0, &format!("# {}", vault::title_of(&rel)));
                let full = self.vault.join(&rel);
                let _ = vault::save(&full, &sheet);
                self.refresh_files();
                let mut doc = Doc::new(rel, sheet);
                doc.disk_mtime = std::fs::metadata(&full).and_then(|m| m.modified()).ok();
                self.docs.push(doc);
                self.docs.len() - 1
            }
        } else {
            // Create a fresh untitled worksheet in the new pane if no other file exists.
            let rel = vault::unique_path(&self.vault, Path::new(""), "Untitled");
            let mut sheet = crate::model::Sheet::default();
            sheet.add(Kind::Text, 40.0, 24.0, &format!("# {}", vault::title_of(&rel)));
            let full = self.vault.join(&rel);
            let _ = vault::save(&full, &sheet);
            self.refresh_files();
            let mut doc = Doc::new(rel, sheet);
            doc.disk_mtime = std::fs::metadata(&full).and_then(|m| m.modified()).ok();
            self.docs.push(doc);
            self.docs.len() - 1
        };
        self.split_panes.push(next_idx);
        self.active_pane = self.split_panes.len() - 1;
        self.active = next_idx;
    }

    pub fn close_pane(&mut self, pane_idx: usize) {
        if pane_idx >= self.split_panes.len() {
            return;
        }
        self.split_panes.remove(pane_idx);
        if self.split_panes.len() <= 1 {
            if let Some(&only) = self.split_panes.first() {
                self.active = only.min(self.docs.len().saturating_sub(1));
            }
            self.split_panes.clear();
            self.active_pane = 0;
        } else {
            if self.active_pane >= self.split_panes.len() {
                self.active_pane = self.split_panes.len() - 1;
            }
            self.active = self.split_panes[self.active_pane];
        }
    }

    pub fn open(&mut self, rel: &Path) {
        if let Some(i) = self.docs.iter().position(|d| d.rel == rel) {
            self.activate_doc(i);
            return;
        }
        let full = self.vault.join(rel);
        match vault::load(&full) {
            Ok(sheet) => {
                let mut doc = Doc::new(rel.to_path_buf(), sheet);
                doc.disk_mtime = std::fs::metadata(&full).and_then(|m| m.modified()).ok();
                doc.base_dir = full.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf);
                self.docs.push(doc);
                let idx = self.docs.len() - 1;
                self.activate_doc(idx);
            }
            Err(e) => self.notify(format!("Couldn't open {}: {e}", rel.display())),
        }
    }

    pub fn open_external_path(&mut self, path: &Path) -> bool {
        let target = resolve_open_target(&self.vault, path);
        if !target.is_absolute() {
            self.refresh_files();
        }
        let prev_active = self.active;
        let prev_len = self.docs.len();
        self.open(&target);
        self.docs.len() > prev_len || self.docs.get(self.active).is_some_and(|d| d.rel == target) || self.active != prev_active
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), 3.5));
    }

    pub fn new_sheet(&mut self, folder: &Path) {
        let rel = vault::unique_path(&self.vault, folder, "Untitled");
        let mut sheet = crate::model::Sheet::default();
        sheet.add(Kind::Text, 40.0, 24.0, &format!("# {}", vault::title_of(&rel)));
        if let Err(e) = vault::save(&self.vault.join(&rel), &sheet) {
            self.notify(format!("Couldn't create the worksheet: {e}"));
            return;
        }
        self.refresh_files();
        self.open(&rel);
        if let Some(d) = self.doc() {
            d.crosshair = egui::pos2(40.0, 96.0);
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if self.docs.get(i).is_some_and(|doc| {
            !doc.needs_save && doc.rel.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("xmcd"))
        }) {
            self.remove_tab(i);
            return;
        }
        if i < self.docs.len() {
            if self.save_doc(i) {
                self.remove_tab(i);
            }
        }
    }

    fn remove_tab(&mut self, i: usize) {
        let new_index = |index| index - usize::from(index > i);
        self.docs.remove(i);
        self.active = new_index(self.active).min(self.docs.len().saturating_sub(1));
        if self.split_panes.is_empty() { return; }
        let focused = self.split_panes[self.active_pane];
        self.split_panes.retain(|&index| index != i);
        for index in &mut self.split_panes { *index = new_index(*index); }
        if self.split_panes.len() <= 1 {
            if let Some(&only) = self.split_panes.first() { self.active = only; }
            self.split_panes.clear();
            self.active_pane = 0;
        } else {
            self.active_pane = self.split_panes.iter().position(|&index|
                focused != i && index == new_index(focused))
                .unwrap_or_else(|| self.active_pane.min(self.split_panes.len() - 1));
            self.active = self.split_panes[self.active_pane];
        }
    }

    pub(crate) fn save_doc(&mut self, i: usize) -> bool {
        let is_import_only = self.docs[i]
            .rel
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sm") || ext.eq_ignore_ascii_case("mcdx"));
        if is_import_only && !self.docs[i].needs_save {
            return true;
        }
        let path = self.vault.join(&self.docs[i].rel);
        let saved = vault::save_with_path(&path, &self.docs[i].sheet);
        if let Err(e) = &saved {
            self.notify(format!("Couldn't save: {e}"));
            self.docs[i].autosave_failed = true;
            return false;
        }
        if let Ok(target) = saved && target != path {
            let name = target.file_name().expect("a saved worksheet has a file name");
            self.docs[i].rel.set_file_name(name);
            self.refresh_files();
        }
        let saved_path = self.vault.join(&self.docs[i].rel);
        self.docs[i].disk_mtime = std::fs::metadata(&saved_path).and_then(|m| m.modified()).ok();
        self.docs[i].needs_save = false;
        self.docs[i].autosave_failed = false;
        true
    }

    pub fn vault_sources(&self, fallback: Option<&Path>) -> Vec<PathBuf> {
        if let Some(path) = fallback.filter(|path| !self.vault_selected.contains(*path)) {
            return vec![path.to_path_buf()];
        }
        let paths: Vec<_> = self.files.iter().filter(|p| self.vault_selected.contains(*p)).cloned().collect();
        if paths.is_empty() {
            self.docs.get(self.active).map(|d| vec![d.rel.clone()]).unwrap_or_default()
        } else {
            paths
        }
    }

    pub fn stage_vault_files(&mut self, mode: VaultClipMode, paths: Vec<PathBuf>, ctx: &egui::Context) {
        if paths.is_empty() {
            return;
        }
        ctx.copy_text(paths.iter().map(|p| self.vault.join(p).display().to_string())
            .collect::<Vec<_>>().join("\n"));
        let verb = if mode == VaultClipMode::Copy { "Copied" } else { "Cut" };
        self.notify(format!("{verb} {} worksheet(s)", paths.len()));
        self.vault_clipboard = Some((mode, paths));
    }

    pub fn paste_vault_files(&mut self, dest: &Path) {
        match self.vault_clipboard.clone() {
            Some((VaultClipMode::Copy, sources)) => self.copy_vault_files(&sources, dest),
            Some((VaultClipMode::Cut, sources)) => self.move_vault_files(&sources, dest),
            None => {}
        }
    }

    pub fn copy_vault_files(&mut self, sources: &[PathBuf], dest: &Path) {
        let mut copied = Vec::new();
        let mut errors = Vec::new();
        for src in sources.iter().filter(|src| self.files.contains(*src)) {
            let target = vault::unique_copy_path(&self.vault, src, dest);
            let from = self.vault.join(src);
            let to = self.vault.join(&target);
            let result = if src.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(vault::EXT)) {
                std::fs::copy(&from, &to).map(|_| ()).map_err(|e| e.to_string())
            } else {
                vault::load(&from).and_then(|sheet| vault::save(&to, &sheet))
            };
            match result {
                Ok(()) => copied.push(target),
                Err(e) => errors.push(format!("{}: {e}", src.display())),
            }
        }
        self.collapsed.remove(dest);
        self.refresh_files();
        self.vault_anchor = copied.first().cloned();
        self.vault_selected = copied.iter().cloned().collect();
        self.notify_file_result("Copied", copied.len(), errors);
    }

    pub fn move_vault_files(&mut self, sources: &[PathBuf], dest: &Path) {
        let mut moved = Vec::new();
        let mut failed = Vec::new();
        let mut errors = Vec::new();
        for src in sources {
            if !self.files.contains(src) { continue; }
            let Some(name) = src.file_name() else { continue; };
            let mut to = dest.join(name);
            if &to == src { continue; }
            let stem = vault::title_of(src);
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or(vault::EXT);
            for k in 1.. {
                if !self.vault.join(&to).exists() { break; }
                to = dest.join(format!("{stem} {k}.{ext}"));
            }
            let target = self.vault.join(&to);
            match std::fs::rename(self.vault.join(src), &target) {
                Ok(()) => {
                    for d in self.docs.iter_mut().filter(|d| &d.rel == src) {
                        d.rel = to.clone();
                        d.base_dir = target.parent().map(Path::to_path_buf);
                        d.needs_calc = true;
                        d.disk_mtime = std::fs::metadata(&target).and_then(|m| m.modified()).ok();
                    }
                    moved.push(to);
                }
                Err(e) => {
                    failed.push(src.clone());
                    errors.push(format!("{}: {e}", src.display()));
                }
            }
        }
        self.collapsed.remove(dest);
        self.refresh_files();
        if !moved.is_empty() {
            self.vault_anchor = moved.first().cloned();
            self.vault_selected = moved.iter().cloned().collect();
        }
        self.vault_clipboard = (!failed.is_empty()).then_some((VaultClipMode::Cut, failed));
        self.notify_file_result("Moved", moved.len(), errors);
    }

    pub fn delete_vault_files(&mut self, targets: &[PathBuf]) {
        let trash = self.vault.join(".trash");
        if let Err(e) = std::fs::create_dir_all(&trash) {
            self.notify(format!("Couldn't open the vault trash: {e}"));
            return;
        }
        let mut deleted = 0;
        let mut errors = Vec::new();
        for rel in targets {
            if !self.files.contains(rel) { continue; }
            let Some(name) = rel.file_name() else { continue; };
            let mut target = trash.join(name);
            let stem = vault::title_of(rel);
            let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or(vault::EXT);
            for k in 1.. {
                if !target.exists() { break; }
                target = trash.join(format!("{stem} {k}.{ext}"));
            }
            match std::fs::rename(self.vault.join(rel), &target) {
                Ok(()) => {
                    if let Some(i) = self.docs.iter().position(|doc| &doc.rel == rel) {
                        self.remove_tab(i);
                    }
                    deleted += 1;
                }
                Err(e) => errors.push(format!("{}: {e}", rel.display())),
            }
        }
        self.vault_selected.clear();
        self.vault_anchor = None;
        self.refresh_files();
        if let Some((_, paths)) = &mut self.vault_clipboard {
            paths.retain(|p| self.files.contains(p));
            if paths.is_empty() { self.vault_clipboard = None; }
        }
        self.notify_file_result("Moved to trash", deleted, errors);
    }

    fn notify_file_result(&mut self, verb: &str, count: usize, errors: Vec<String>) {
        let mut message = format!("{verb} {count} worksheet(s)");
        if let Some(first) = errors.first() {
            message.push_str(&format!(". {} failed: {first}", errors.len()));
        }
        self.notify(message);
    }

    pub fn clear_vault_selection(&mut self) {
        self.vault_selected.clear();
        self.vault_anchor = None;
        if matches!(self.vault_clipboard, Some((VaultClipMode::Cut, _))) {
            self.vault_clipboard = None;
        }
    }

    pub fn rename_file(&mut self, rel: &Path, new_name: &str) {
        let clean: String = new_name.chars().filter(|c| !"/\\:*?\"<>|".contains(*c)).collect();
        let clean = clean.trim();
        if clean.is_empty() {
            return;
        }
        let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or(vault::EXT);
        let folder = rel.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let new_rel = folder.join(format!("{clean}.{ext}"));
        if new_rel == rel {
            return;
        }
        if self.vault.join(&new_rel).exists() {
            self.notify("A worksheet with that name already exists");
            return;
        }
        match std::fs::rename(self.vault.join(rel), self.vault.join(&new_rel)) {
            Ok(()) => {
                for d in &mut self.docs {
                    if d.rel == rel {
                        d.rel = new_rel.clone();
                    }
                }
                if self.vault_selected.remove(rel) { self.vault_selected.insert(new_rel.clone()); }
                if self.vault_anchor.as_deref() == Some(rel) { self.vault_anchor = Some(new_rel.clone()); }
                if let Some((_, paths)) = &mut self.vault_clipboard {
                    for path in paths.iter_mut().filter(|p| p.as_path() == rel) {
                        *path = new_rel.clone();
                    }
                }
                self.refresh_files();
            }
            Err(e) => self.notify(format!("Couldn't rename: {e}")),
        }
    }

    pub fn apply_insert_matrix(&mut self, rows: usize, cols: usize) {
        let rows = rows.clamp(1, 20);
        let cols = cols.clamp(1, 20);
        if let Some(d) = self.doc() {
            if let Some((mid, ed)) = &mut d.math_editor {
                let mid = *mid;
                ed.insert_matrix(rows, cols);
                let src = ed.to_source();
                if let Some(r) = d.sheet.get_mut(mid) {
                    r.text = src;
                }
                d.focus_edit = true;
                d.changed();
            } else {
                let id = d.insert(Kind::Math, "");
                if let Some((_, ed)) = &mut d.math_editor {
                    ed.insert_matrix(rows, cols);
                    let src = ed.to_source();
                    if let Some(r) = d.sheet.get_mut(id) {
                        r.text = src;
                    }
                }
                d.focus_edit = true;
                d.changed();
            }
        }
    }

    pub fn import_xmcd_file(&mut self, path: &Path) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let sheet = if ext.eq_ignore_ascii_case("mcdx") {
            match crate::mcdx::import_mcdx_file(path) {
                Ok(s) => s,
                Err(e) => {
                    self.notify(format!("Couldn't import .mcdx: {e}"));
                    return;
                }
            }
        } else {
            let xml = match std::fs::read_to_string(path) {
                Ok(s) => s,
                Err(e) => {
                    self.notify(format!("Couldn't read {}: {e}", path.display()));
                    return;
                }
            };
            let res = if ext.eq_ignore_ascii_case("sm") {
                crate::smath::import_sm(&xml)
            } else {
                crate::xmcd::import_xmcd_with_base(&xml, path.parent().unwrap_or_else(|| Path::new(".")))
            };
            match res {
                Ok(s) => s,
                Err(e) => {
                    self.notify(format!("Couldn't import .{}: {e}", if ext.is_empty() { "xmcd" } else { ext }));
                    return;
                }
            }
        };
        let n_regions = sheet.regions.len();
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Imported".into());
        let folder = self.doc().and_then(|d| d.rel.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        let rel = vault::unique_path(&self.vault, &folder, &stem);
        if let Err(e) = vault::save(&self.vault.join(&rel), &sheet) {
            self.notify(format!("Couldn't save imported worksheet: {e}"));
            return;
        }
        self.refresh_files();
        self.open(&rel);
        self.notify(format!("Imported “{stem}” ({n_regions} regions)"));
    }

    pub fn export_file(&mut self, path: &Path) {
        let Some(d) = self.docs.get(self.active) else { return };
        let base_dir = self.vault.join(&d.rel).parent().map(Path::to_path_buf);
        let bytes = match self.export_format {
            ExportFormat::Xmcd => Ok(crate::xmcd::export_xmcd_with_options(&d.sheet,
                crate::xmcd::ExportOptions { split_range_eval: self.export_split_range_eval }).into_bytes()),
            ExportFormat::Docx => calcnote::export_docx::export_sheet_docx_in_dir(&d.sheet,
                &calcnote::export_docx::DocxExportOptions { gost_style: self.export_gost_style,
                    include_plots: self.export_include_plots, title: Some(d.title()) }, base_dir),
            ExportFormat::Pdf => calcnote::export_pdf::export_sheet_pdf_in_dir(&d.sheet,
                &calcnote::export_pdf::PdfExportOptions { include_plots: self.export_include_plots,
                    title: Some(d.title()) }, base_dir),
        };
        match bytes.and_then(|data| calcnote::vault::write_export(path, &data)) {
            Ok(()) => {
                self.refresh_files();
                self.notify(format!("Exported to {}", path.display()));
            }
            Err(e) => self.notify(format!("Couldn't export worksheet: {e}")),
        }
    }

    fn export_preview(&mut self, index: usize, format: word_preview::Export) {
        let Some(doc) = self.docs.get(index) else { return; };
        let (label, ext) = match format {
            word_preview::Export::Word => ("Word report", "docx"),
            word_preview::Export::Pdf => ("PDF report", "pdf"),
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(label).set_file_name(format!("{}.{}", doc.title(), ext))
            .add_filter(label, &[ext]).save_file() else { return; };
        let base = self.vault.join(&doc.rel).parent().map(Path::to_path_buf);
        let bytes = match format {
            word_preview::Export::Word => calcnote::export_docx::export_sheet_docx_in_dir(
                &doc.sheet, &calcnote::export_docx::DocxExportOptions {
                    include_plots: true, gost_style: doc.preview_gost, title: Some(doc.title()),
                }, base),
            word_preview::Export::Pdf => calcnote::export_pdf::export_sheet_pdf_for_report(
                &doc.sheet, &calcnote::export_pdf::PdfExportOptions {
                    include_plots: true, title: Some(doc.title()),
                }, base, doc.preview_gost),
        };
        match bytes.and_then(|data| vault::write_export(&path, &data)) {
            Ok(()) => self.notify(format!("Exported to {}", path.display())),
            Err(error) => self.notify(format!("Couldn't export worksheet: {error}")),
        }
    }

    fn draw_pane(
        &mut self, ui: &mut egui::Ui, index: usize, pending: &mut Option<String>,
        typing_allowed: bool, open_matrix: &mut bool,
    ) {
        let Some(doc) = self.docs.get_mut(index) else { return; };
        doc.base_dir = self.vault.join(&doc.rel).parent().map(Path::to_path_buf);
        match doc.view_mode {
            ViewMode::Sheet => {
                if let Some(cmd) = sheet_view::show(ui, doc, &self.vault, &self.theme,
                    pending, typing_allowed, open_matrix) {
                    self.activate_doc(index);
                    self.run(cmd, ui.ctx());
                }
            }
            ViewMode::WordPreview => {
                if let Some(format) = word_preview::show(ui, doc, &self.theme, typing_allowed) {
                    self.export_preview(index, format);
                }
            }
        }
    }

    fn insert_picture(&mut self, path: &Path) {
        if self.docs.get(self.active).is_none() {
            self.notify("Open a worksheet first to insert images");
            return;
        }
        let image = match image::open(path) {
            Ok(image) => image,
            Err(err) => { self.notify(format!("Couldn't open image: {err}")); return; }
        };
        let (w,h) = (image.width() as f32, image.height() as f32);
        let mut bytes = std::io::Cursor::new(Vec::new());
        if let Err(err) = image.write_to(&mut bytes, image::ImageFormat::Png) {
            self.notify(format!("Couldn't encode image as PNG: {err}"));
            return;
        }
        let scale = (420.0 / w).min(420.0 / h).min(1.0);
        let spec = crate::model::ImageSpec { png_b64: crate::xmcd::base64_encode(bytes.get_ref()),
            w: w * scale, h: h * scale };
        let title = path.file_stem().and_then(|x| x.to_str()).unwrap_or_default();
        if let Some(d) = self.doc() {
            let id = d.insert(Kind::Image, title);
            d.sheet.get_mut(id).unwrap().image = Some(spec);
            d.focus_edit = false;
        }
        self.notify("Inserted image onto worksheet");
    }

    pub fn run(&mut self, cmd: Cmd, ctx: &egui::Context) {
        match cmd {
            Cmd::NewSheet => {
                let folder = self.doc().and_then(|d| d.rel.parent().map(|p| p.to_path_buf())).unwrap_or_default();
                self.new_sheet(&folder);
            }
            Cmd::QuickOpen => {
                self.cmd_open = true;
                self.cmd_files = true;
                self.cmd_query.clear();
                self.cmd_index = 0;
            }
            Cmd::InsertMath => {
                if let Some(d) = self.doc() {
                    d.insert_in_view(Kind::Math, "");
                }
            }
            Cmd::InsertText => {
                if let Some(d) = self.doc() {
                    d.insert_in_view(Kind::Text, "");
                }
            }
            Cmd::InsertPlot => {
                if let Some(d) = self.doc() {
                    d.editing = None;
                    d.math_editor = None;
                    d.insert_in_view(Kind::Plot, "");
                }
            }
            Cmd::InsertPlot3d | Cmd::InsertPolarPlot | Cmd::InsertContourPlot | Cmd::InsertVectorFieldPlot => {
                if let Some(d) = self.doc() {
                    d.editing = None;
                    d.math_editor = None;
                    let id = d.insert_in_view(Kind::Plot, "");
                    if let Some(r) = d.sheet.get_mut(id) {
                        r.plot = Some(match cmd {
                            Cmd::InsertPolarPlot => PlotSpec::default_polar(),
                            Cmd::InsertContourPlot => PlotSpec::default_contour(),
                            Cmd::InsertVectorFieldPlot => PlotSpec::default_vector_field(),
                            _ => PlotSpec::default_3d(),
                        });
                    }
                    d.changed();
                }
            }
            Cmd::InsertMatrix => {
                self.matrix_dialog = Some(("2".into(), "2".into(), true));
            }
            Cmd::InsertFunction => {
                self.func_dialog = true;
                self.func_dialog_focus = true;
            }
            Cmd::InsertImage => {
                if self.docs.get(self.active).is_none() {
                    self.notify("Open a worksheet first to insert images");
                } else if let Some(path) = rfd::FileDialog::new()
                    .set_title("Insert Image")
                    .add_filter("Images", &["png", "jpg", "jpeg", "bmp"])
                    .pick_file()
                {
                    self.insert_picture(&path);
                }
            }
            Cmd::ImportXmcd => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Import Mathcad / SMath worksheet")
                    .add_filter("Mathcad & SMath (*.xmcd, *.mcdx, *.sm)", &["xmcd", "mcdx", "sm"])
                    .add_filter("Mathcad 15 (*.xmcd)", &["xmcd"])
                    .add_filter("Mathcad Prime (*.mcdx)", &["mcdx"])
                    .add_filter("SMath Studio (*.sm)", &["sm"])
                    .pick_file()
                {
                    self.import_xmcd_file(&path);
                }
            }
            Cmd::ExportXmcd | Cmd::ExportDocx | Cmd::ExportPdf => {
                if self.docs.get(self.active).is_none() {
                    self.notify("Open a worksheet first");
                    return;
                }
                self.export_format = match cmd {
                    Cmd::ExportDocx => ExportFormat::Docx, Cmd::ExportPdf => ExportFormat::Pdf, _ => ExportFormat::Xmcd,
                };
                self.export_dialog = true;
            }
            Cmd::ToggleLeft => self.left_open = !self.left_open,
            Cmd::ToggleRight => self.right_open = !self.right_open,
            Cmd::SplitRight => self.split_right(None),
            Cmd::ToggleTheme => {
                self.theme = if self.theme.dark { Theme::light() } else { Theme::dark() };
                self.theme_dirty = true;
            }
            Cmd::Undo => {
                if let Some(d) = self.doc() {
                    d.undo();
                }
            }
            Cmd::Redo => {
                if let Some(d) = self.doc() {
                    d.redo();
                }
            }
            Cmd::DeleteSelected => {
                if let Some(d) = self.doc() {
                    d.delete_selected();
                }
            }
            Cmd::CopyText => {
                if let Some(d) = self.doc() {
                    let t = d.sheet.to_text();
                    ctx.copy_text(t);
                    self.notify("Worksheet copied as text");
                }
            }
            Cmd::CopySelected | Cmd::CutSelected | Cmd::CopyAsMathcad | Cmd::CopyAsSmath => {
                self.copy_regions(cmd, ctx);
            }
            Cmd::ExportSelectionMathcad | Cmd::ExportSelectionSmath => self.export_selection(cmd),
            Cmd::PasteClipboard => {
                self.vault_focus = false;
                self.plain_paste_requested = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            Cmd::ToggleWordPreview => {
                self.vault_focus = false;
                if let Some(d) = self.doc() {
                    d.finish_editing();
                    d.preview_editing = None;
                    d.view_mode = match d.view_mode {
                        ViewMode::Sheet => ViewMode::WordPreview,
                        ViewMode::WordPreview => ViewMode::Sheet,
                    };
                }
            }
            Cmd::MoreDecimals | Cmd::FewerDecimals => {
                if let Some(d) = self.doc() {
                    let n = d.sheet.decimals as i32 + if cmd == Cmd::MoreDecimals { 1 } else { -1 };
                    d.sheet.decimals = n.clamp(0, 12) as usize;
                    d.changed();
                }
            }
            Cmd::Recalculate => {
                if let Some(d) = self.doc() {
                    d.request_recalc();
                }
            }
            Cmd::SeparateRegions => {
                let msg = if let Some(d) = self.doc() {
                    let moved = d.separate_regions();
                    if moved == 0 {
                        "No overlapping regions".to_string()
                    } else {
                        format!("Separated {moved} overlapping region{}", if moved == 1 { "" } else { "s" })
                    }
                } else {
                    String::new()
                };
                if !msg.is_empty() {
                    self.notify(msg);
                }
            }
            Cmd::CloseTab => {
                let a = self.active;
                self.close_tab(a);
            }
            Cmd::Search => {
                self.left_open = true;
                self.left_tab = LeftTab::Search;
            }
            Cmd::ShowVariables => {
                self.right_open = true;
                self.right_tab = RightTab::Variables;
            }
            Cmd::ShowPalette => {
                self.right_open = true;
                self.right_tab = RightTab::Palette;
            }
            Cmd::ShowOutline => {
                self.right_open = true;
                self.right_tab = RightTab::Outline;
            }
            Cmd::RenameSheet => {
                if let Some(d) = self.docs.get(self.active) {
                    self.rename = Some((d.rel.clone(), d.title()));
                }
            }
            Cmd::DeleteSheet => {
                if let Some(rel) = self.docs.get(self.active).map(|d| d.rel.clone()) {
                    self.vault_confirm_delete = Some(vec![rel]);
                }
            }
            Cmd::SwitchVault => {
                self.vault_dialog = true;
            }
            Cmd::CheckUpdates => {
                self.update_dialog = true;
                crate::updater::spawn_check(self.update_state.clone(), ctx.clone());
            }
            Cmd::RegisterFileAssoc => match crate::win_assoc::register_now() {
                Ok(()) => self.notify("Registered .calc file association in Windows Explorer"),
                Err(e) => self.notify(format!("Couldn't register file association: {e}")),
            },
        }
    }

    fn copy_regions(&mut self, cmd: Cmd, ctx: &egui::Context) {
        use calcnote::clipboard;
        if let Some(d) = self.doc() {
            let ids = d.selected_ids();
            if ids.is_empty() { return; }
            if d.needs_calc { d.recalc(); }
            let mut text = match cmd {
                Cmd::CopyAsMathcad => clipboard::regions_to_xmcd(&d.sheet, &ids),
                Cmd::CopyAsSmath => clipboard::regions_to_smath_xml(&d.sheet, &ids),
                _ => clipboard::regions_to_plain_text(&d.sheet, &d.calc, &ids),
            };
            if text.is_empty() { text.push('\n'); }
            let regions = if cmd == Cmd::CutSelected {
                d.cut_selected()
            } else {
                d.sheet.order().into_iter().filter(|id| ids.contains(id))
                    .filter_map(|id| d.sheet.get(id).cloned()).collect()
            };
            ctx.copy_text(text.clone());
            self.region_clipboard = Some((text, regions));
        }
    }

    fn export_selection(&mut self, cmd: Cmd) {
        let Some(doc) = self.docs.get(self.active) else { return; };
        let ids = doc.selected_ids();
        if ids.is_empty() { return; }
        let (label, ext, xml) = if cmd == Cmd::ExportSelectionMathcad {
            ("Mathcad worksheet", "xmcd", calcnote::clipboard::regions_to_xmcd(&doc.sheet, &ids))
        } else {
            ("SMath worksheet", "sm", calcnote::clipboard::regions_to_smath_worksheet(&doc.sheet, &ids))
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{} - selection.{ext}", doc.title()))
            .add_filter(label, &[ext]).save_file()
        {
            match vault::write_export(&path, xml.as_bytes()) {
                Ok(()) => self.notify(format!("Exported selection to {}", path.display())),
                Err(error) => self.notify(format!("Couldn't export selection: {error}")),
            }
        }
    }

    fn sheet_clipboard_events(&mut self, ctx: &egui::Context) {
        let force = ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(
            Modifiers::COMMAND | Modifiers::SHIFT, Key::V)));
        let events = ctx.input_mut(|i| {
            let mut clipboard = Vec::new();
            i.events.retain(|event| {
                if matches!(event, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)) {
                    clipboard.push(event.clone());
                    false
                } else {
                    true
                }
            });
            clipboard
        });
        if force && !events.iter().any(|e| matches!(e, egui::Event::Paste(_))) {
            self.plain_paste_requested = Some(ctx.input(|i| i.time) + 0.5);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        for event in events {
            match event {
                egui::Event::Copy => self.copy_regions(Cmd::CopySelected, ctx),
                egui::Event::Cut => self.copy_regions(Cmd::CutSelected, ctx),
                egui::Event::Paste(text) => {
                    use calcnote::clipboard::{parse_pasted, plain_paste};
                    let plain = self.plain_paste_requested.take().is_some_and(|until| ctx.input(|i| i.time <= until));
                    let regions = if force || plain {
                        plain_paste(&text).regions
                    } else if let Some((_, regions)) = self.region_clipboard.as_ref()
                        .filter(|(signature, _)| signature == &text)
                    {
                        regions.clone()
                    } else {
                        parse_pasted(&text).regions
                    };
                    if let Some(d) = self.doc() { d.paste_regions(regions); }
                }
                _ => {}
            }
        }
    }

    pub fn modal_open(&self) -> bool {
        self.cmd_open || self.rename.is_some() || self.matrix_dialog.is_some()
            || self.func_dialog || self.export_dialog || self.vault_confirm_delete.is_some()
            || self.vault_dialog || self.update_dialog
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos()
            .is_some_and(|p| !self.vault_panel_rect.is_some_and(|rect| rect.contains(p))))
            || !self.left_open || self.left_tab != LeftTab::Files
        {
            self.vault_focus = false;
        }
        if self.modal_open() {
            return;
        }
        let is_editing = self.docs.get(self.active).is_some_and(|d|
            d.editing.is_some() || d.math_editor.is_some() || d.preview_editing.is_some());
        let math_editing = self.docs.get(self.active).is_some_and(|d| d.math_editor.is_some());
        let typing = ctx.memory(|m| m.focused().is_some()) || is_editing;
        let search_focused = self.left_open && self.left_tab == LeftTab::Search && ctx.egui_wants_keyboard_input();
        if !self.vault_focus && !is_editing && !search_focused {
            self.sheet_clipboard_events(ctx);
        }
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let mut fire = vec![];
        ctx.input_mut(|i| {
            if i.consume_shortcut(&sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::P)) {
                fire.push(Some(Cmd::ToggleWordPreview));
            } else if !i.modifiers.shift && i.consume_shortcut(&sc(Modifiers::COMMAND, Key::P)) {
                fire.push(None);
            }
            let global_list = [
                (sc(Modifiers::COMMAND, Key::O), Some(Cmd::QuickOpen)),
                (sc(Modifiers::COMMAND, Key::N), Some(Cmd::NewSheet)),
                (sc(Modifiers::COMMAND, Key::W), Some(Cmd::CloseTab)),
                (sc(Modifiers::COMMAND, Key::E), Some(Cmd::InsertFunction)),
                (sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::F), Some(Cmd::Search)),
                (sc(Modifiers::NONE, Key::F9), Some(Cmd::Recalculate)),
            ];
            for (s, c) in global_list {
                if i.consume_shortcut(&s) {
                    fire.push(c);
                }
            }
            // Do not hijack Ctrl+[, Ctrl+], Ctrl+1..9, Ctrl+G, Ctrl+I, Ctrl+M, Ctrl+Z, Ctrl+Y while editing.
            if !is_editing {
                let nav_list = [
                    (sc(Modifiers::COMMAND, Key::OpenBracket), Some(Cmd::ToggleLeft)),
                    (sc(Modifiers::COMMAND, Key::CloseBracket), Some(Cmd::ToggleRight)),
                    (sc(Modifiers::COMMAND, Key::Num2), Some(Cmd::InsertPlot)),
                    (sc(Modifiers::COMMAND, Key::M), Some(Cmd::InsertMatrix)),
                ];
                for (s, c) in nav_list {
                    if !i.modifiers.shift && i.consume_shortcut(&s) {
                        fire.push(c);
                    }
                }
            }
            if !typing && !self.vault_focus {
                if i.consume_shortcut(&sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) || i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Y)) {
                    fire.push(Some(Cmd::Redo));
                } else if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Z)) {
                    fire.push(Some(Cmd::Undo));
                }
            } else if math_editing && !self.vault_focus && !i.modifiers.shift
                && i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Z))
            {
                fire.push(Some(Cmd::Undo));
            }
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::S)) {
                if let Some(doc) = self.doc() {
                    doc.autosave_failed = false;
                }
                fire.push(Some(Cmd::Recalculate));
            }
        });
        for f in fire {
            match f {
                None => {
                    self.cmd_open = true;
                    self.cmd_files = false;
                    self.cmd_query.clear();
                    self.cmd_index = 0;
                }
                Some(c) => self.run(c, ctx),
            }
        }
    }

    fn autosave(&mut self) {
        for i in 0..self.docs.len() {
            let doc = &self.docs[i];
            if doc.needs_save
                && !doc.autosave_failed
                && doc.editing.is_none()
                && doc.preview_editing.is_none()
            {
                self.save_doc(i);
            }
        }
    }

    /// Reload open worksheets and refresh the vault file list automatically when modified
    /// externally (e.g. via Explorer or `calcnote-mcp`), Obsidian-style.
    fn poll_disk_changes(&mut self, ctx: &egui::Context) {
        if self.shot.is_some() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(800));
        if self.last_disk_poll.elapsed() < std::time::Duration::from_millis(600) {
            return;
        }
        self.last_disk_poll = std::time::Instant::now();

        let latest = vault::list(&self.vault);
        if latest != self.files {
            self.files = latest;
            ctx.request_repaint();
        }

        for d in &mut self.docs {
            if d.needs_save || d.editing.is_some() || d.math_editor.is_some() || d.preview_editing.is_some() {
                continue;
            }
            let full = self.vault.join(&d.rel);
            let Ok(mtime) = std::fs::metadata(&full).and_then(|m| m.modified()) else { continue };
            if d.disk_mtime.is_some_and(|prev| mtime <= prev) {
                continue;
            }
            if let Ok(sheet) = vault::load(&full) {
                d.reload_sheet(sheet);
                d.disk_mtime = Some(mtime);
                d.textures.clear();
                ctx.request_repaint();
            }
        }
    }

    /// Handle OS drag-and-drop of `.calc`, `.xmcd`, `.mcdx`, `.sm`, and image files into the window.
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let (dropped, hovering) = ctx.input(|i| (i.raw.dropped_files.clone(), !i.raw.hovered_files.is_empty()));

        if hovering {
            let screen = ctx.viewport_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_files_overlay"),
            ));
            painter.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(120));
            let card = screen.shrink(28.0);
            painter.rect_stroke(
                card,
                14.0,
                egui::Stroke::new(2.5, self.theme.accent),
                egui::StrokeKind::Inside,
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Drop .calc, .xmcd, .mcdx, .sm or image files to add to vault",
                egui::FontId::proportional(18.0),
                egui::Color32::WHITE,
            );
        }

        for file in dropped {
            let path = file.path().to_path_buf();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            match ext.as_str() {
                "xmcd" | "mcdx" | "sm" => {
                    self.import_xmcd_file(&path);
                }
                "calc" => {
                    if let Ok(rel) = path.strip_prefix(&self.vault) {
                        let rel = rel.to_path_buf();
                        self.refresh_files();
                        self.open(&rel);
                    } else {
                        match vault::load(&path) {
                            Ok(sheet) => {
                                let stem = path
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "Imported".into());
                                let folder = self
                                    .doc()
                                    .and_then(|d| d.rel.parent().map(|p| p.to_path_buf()))
                                    .unwrap_or_default();
                                let rel = vault::unique_path(&self.vault, &folder, &stem);
                                if let Err(e) = vault::save(&self.vault.join(&rel), &sheet) {
                                    self.notify(format!("Couldn't copy worksheet to vault: {e}"));
                                } else {
                                    self.refresh_files();
                                    self.open(&rel);
                                    self.notify(format!("Added “{stem}” to vault"));
                                }
                            }
                            Err(e) => self.notify(format!("Couldn't open {}: {e}", path.display())),
                        }
                    }
                }
                "png" | "jpg" | "jpeg" | "bmp" => self.insert_picture(&path),
                _ => {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.notify(format!("Unsupported file type: {name}"));
                }
            }
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == 120 {
            let buf = self.shot_buf.clone();
            ctx.request_screenshot(move |img| {
                *buf.lock().unwrap() = Some(img);
            });
        }
        let img = self.shot_buf.lock().unwrap().take();
        if let Some(img) = img {
            let [w, h] = img.size;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                rgba.extend_from_slice(&p.to_srgba_unmultiplied());
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                Some(im) => {
                    if let Err(e) = im.save(&path) {
                        eprintln!("could not save screenshot: {e}");
                    }
                }
                None => eprintln!("could not build screenshot image"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.frames > 600 {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.theme_dirty {
            self.theme.apply(&ctx);
            self.theme_dirty = false;
        }
        self.shortcuts(&ctx);
        self.chrome(ui);
        self.handle_dropped_files(&ctx);
        self.autosave();
        self.poll_disk_changes(&ctx);
        if let Some((_, t)) = &mut self.toast {
            *t -= ctx.input(|i| i.stable_dt).min(0.1) as f64;
            if *t <= 0.0 {
                self.toast = None;
            } else {
                ctx.request_repaint();
            }
        }
        self.screenshot(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::EditNode;
    use crate::model::Sheet;

    #[test]
    fn failed_save_keeps_import_dirty_and_tab_open_until_retry() {
        let root = std::env::temp_dir().join(format!("calcnote-save-retry-{}", std::process::id()));
        let folder = root.join("worksheets");
        let rel = Path::new("worksheets/beam.sm");
        let original = b"<worksheet><regions></regions></worksheet>";
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(root.join(rel), original).unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.clone(), None, vec![]);
        let original_mtime = app.docs[0].disk_mtime.unwrap();
        app.docs[0].sheet.add(Kind::Math, 0.0, 0.0, "x := 5");
        app.docs[0].changed();

        let moved_folder = root.join("moved");
        std::fs::rename(&folder, &moved_folder).unwrap();
        std::fs::write(&folder, b"blocks creation of the parent directory").unwrap();
        app.autosave();
        assert!(app.toast.as_ref().unwrap().0.contains("Couldn't save"));
        app.toast = None;
        app.close_tab(0);
        assert!(app.toast.as_ref().unwrap().0.contains("Couldn't save"));
        assert_eq!(app.docs.len(), 1);
        assert!(app.docs[0].needs_save);
        assert_eq!(app.docs[0].rel, rel);
        assert_eq!(app.docs[0].disk_mtime, Some(original_mtime));
        assert_eq!(app.docs[0].sheet.regions[0].text, "x := 5");

        std::fs::remove_file(&folder).unwrap();
        std::fs::rename(&moved_folder, &folder).unwrap();
        app.toast = None;
        app.autosave();
        let saved = root.join(rel.with_extension(vault::EXT));
        assert!(app.docs[0].needs_save && app.toast.is_none() && !saved.exists());

        let mut out = ctx.run_ui(egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::S,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
            ..Default::default()
        }, |ui| app.shortcuts(ui.ctx()));
        out.textures_delta.clear();
        app.autosave();
        assert!(!app.docs[0].needs_save);
        assert_eq!(app.docs[0].rel, rel.with_extension(vault::EXT));
        assert_eq!(vault::load(&saved).unwrap().regions[0].text, "x := 5");
        assert_eq!(std::fs::read(root.join(rel)).unwrap().as_slice(), original);
        app.close_tab(0);
        assert!(app.docs.is_empty());
        std::fs::remove_file(saved).unwrap();
        std::fs::remove_file(root.join(rel)).unwrap();
        std::fs::remove_dir(folder).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn clipboard_shortcuts_route_to_sheet_or_vault() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, PathBuf::from(""), None, vec![]);
        let mut sheet = Sheet::default();
        let id = sheet.add(Kind::Math, 25.0, 25.0, "x := 2");
        app.docs = vec![Doc::new("test.calc".into(), sheet)];
        app.active = 0;
        app.doc().unwrap().select_only(id);
        let frame = |app: &mut App, events| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                app.shortcuts(ui.ctx());
                app.chrome(ui);
            });
            out.textures_delta.clear();
        };
        frame(&mut app, vec![egui::Event::Copy]);
        assert_eq!(app.region_clipboard.as_ref().unwrap().0, "x := 2");
        frame(&mut app, vec![egui::Event::Cut]);
        assert!(app.doc().unwrap().sheet.regions.is_empty());
        frame(&mut app, vec![egui::Event::Paste("x := 2".into())]);
        assert_eq!(app.doc().unwrap().sheet.regions[0].kind, Kind::Math);
        frame(&mut app, vec![egui::Event::Key {
            key: Key::V, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
        }, egui::Event::Paste("x := 2".into())]);
        assert_eq!(app.doc().unwrap().sheet.regions[1].kind, Kind::Text);

        app.files = vec!["a.calc".into(), "folder/b.calc".into(), "folder/c.calc".into()];
        app.vault_selected.insert("a.calc".into());
        app.vault_focus = true;
        frame(&mut app, vec![egui::Event::Cut]);
        assert_eq!(app.vault_clipboard, Some((VaultClipMode::Cut, vec!["a.calc".into()])));
        assert_eq!(app.doc().unwrap().sheet.regions.len(), 2);
        frame(&mut app, vec![egui::Event::Key {
            key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }]);
        assert!(app.vault_selected.is_empty() && app.vault_clipboard.is_none());
    }

    #[test]
    fn vault_file_operations_keep_open_split_panes_consistent() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx);
        let root = std::env::temp_dir().join(format!("calcnote-vault-ops-{}", std::process::id()));
        std::fs::create_dir_all(root.join("folder")).unwrap();
        let sources: Vec<PathBuf> = ["a.calc", "b.calc", "c.calc"].into_iter().map(PathBuf::from).collect();
        for path in &sources { vault::save(&root.join(path), &Sheet::default()).unwrap(); }
        let mut app = App::new(&creation, root.clone(), None, vec![]);
        app.open(&sources[1]);
        app.open(&sources[2]);
        app.split_panes = vec![0, 1, 2];
        app.active_pane = 2;
        app.active = 2;
        app.copy_vault_files(&sources[..1], Path::new(""));
        assert!(root.join("a (copy).calc").exists());
        app.move_vault_files(&sources[..2], Path::new("folder"));
        assert_eq!(app.docs[0].rel, Path::new("folder/a.calc"));
        assert_eq!(app.docs[1].rel, Path::new("folder/b.calc"));
        app.delete_vault_files(&[PathBuf::from("folder/a.calc")]);
        assert_eq!(app.split_panes, [0, 1]);
        assert_eq!(app.active, 1);
        assert_eq!(app.docs[app.active].rel, Path::new("c.calc"));
        assert!(root.join(".trash/a.calc").exists());
        drop(app);
        for name in [".trash/a.calc", "folder/b.calc", "a (copy).calc", "c.calc"] {
            std::fs::remove_file(root.join(name)).unwrap();
        }
        std::fs::remove_dir(root.join(".trash")).unwrap();
        std::fs::remove_dir(root.join("folder")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn autosave_keeps_both_import_formats_separate_from_existing_native_worksheet() {
        use std::io::Write;

        let root = std::env::temp_dir().join(format!("calcnote-import-autosave-{}", std::process::id()));
        let folder = root.join("worksheets");
        std::fs::create_dir_all(&folder).unwrap();
        let native = folder.join("beam.calc");
        let mut existing = Sheet::default();
        existing.add(Kind::Math, 0.0, 0.0, "original := 1");
        vault::save(&native, &existing).unwrap();
        let original = std::fs::read(&native).unwrap();
        let sm = Path::new("worksheets/beam.SM");
        let xml = b"<worksheet><regions></regions></worksheet>";
        std::fs::write(root.join(sm), xml).unwrap();
        let mcdx = Path::new("worksheets/beam.mcdx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(root.join(mcdx)).unwrap());
        zip.start_file("mathcad/worksheet.xml", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(xml).unwrap();
        drop(zip.finish().unwrap());
        let original_mcdx = std::fs::read(root.join(mcdx)).unwrap();

        let creation = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = App::new(&creation, root.clone(), None, vec![]);
        for (source, target) in [(sm, "worksheets/beam 1.calc"), (mcdx, "worksheets/beam 2.calc")] {
            app.open(source);
            let doc = app.doc().unwrap();
            let id = doc.sheet.add(Kind::Math, 0.0, 0.0, "imported := 2");
            doc.changed();
            app.autosave();
            let doc = app.doc().unwrap();
            assert_eq!(doc.rel, Path::new(target));
            assert!(!doc.needs_save);
            assert_eq!(doc.disk_mtime, std::fs::metadata(root.join(target)).unwrap().modified().ok());
            assert_eq!(vault::load(&root.join(target)).unwrap().regions[0].text, "imported := 2");

            doc.sheet.get_mut(id).unwrap().text = "imported := 3".into();
            doc.changed();
            app.autosave();
            assert_eq!(app.doc().unwrap().rel, Path::new(target));
            assert_eq!(vault::load(&root.join(target)).unwrap().regions[0].text, "imported := 3");
        }
        assert_eq!(std::fs::read(native).unwrap(), original);
        assert_eq!(std::fs::read(root.join(sm)).unwrap().as_slice(), xml);
        assert_eq!(std::fs::read(root.join(mcdx)).unwrap(), original_mcdx);
        for name in ["beam.calc", "beam 1.calc", "beam 2.calc", "beam.SM", "beam.mcdx"] {
            std::fs::remove_file(folder.join(name)).unwrap();
        }
        std::fs::remove_dir(folder).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn preview_switch_renders_pages_and_reuses_plot_texture() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, PathBuf::from(""), None, vec![]);
        let mut sheet = Sheet::default();
        let text = sheet.add(Kind::Text, 25.0, 25.0, "# Заголовок\nСтрока");
        sheet.add(Kind::Math, 25.0, 80.0, "a := 1/2");
        let plot = sheet.add(Kind::Plot, 25.0, 150.0, "");
        app.docs = vec![Doc::new("preview-test.calc".into(), sheet)];
        app.active = 0;
        let frame = |app: &mut App, events| {
            let mut out = ctx.run_ui(egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
                ..Default::default()
            }, |ui| {
                app.shortcuts(ui.ctx());
                app.chrome(ui);
            });
            out.textures_delta.clear();
            out.shapes.len()
        };
        let shapes = frame(&mut app, vec![egui::Event::Key {
            key: Key::P, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
        }]);
        assert!(shapes > 0);
        let doc = app.doc().unwrap();
        assert_eq!(doc.view_mode, ViewMode::WordPreview);
        let tex = doc.preview_textures[&plot].1.as_ref().unwrap().id();
        let version = doc.calc_rev;
        doc.preview_editing = Some(text);
        doc.preview_focus = true;
        let _ = frame(&mut app, vec![]);
        let _ = frame(&mut app, vec![egui::Event::Paste("Правка".into())]);
        let doc = app.doc().unwrap();
        assert!(doc.sheet.get(text).unwrap().text.contains("Правка"));
        assert!(doc.calc_rev > version);
        let new_tex = doc.preview_textures.get(&plot).and_then(|(_, t)| t.as_ref()).map(|t| t.id());
        let _ = frame(&mut app, vec![]);
        let doc = app.doc().unwrap();
        let refreshed = doc.preview_textures[&plot].1.as_ref().unwrap().id();
        assert_ne!(tex, refreshed);
        if let Some(new_tex) = new_tex { assert_eq!(new_tex, refreshed); }
    }

    #[test]
    fn closing_xmcd_preserves_clean_file_and_saves_active_text_changes() {
        let root = std::env::temp_dir().join(format!("calcnote-xmcd-close-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let rel = Path::new("layout.XMCD");
        let path = root.join(rel);
        let mut sheet = Sheet::default();
        sheet.add(Kind::Text, 25.0, 25.0, "Original");
        let source = crate::xmcd::export_xmcd(&sheet)
            .replace("orientation=\"portrait\"", "orientation=\"landscape\"")
            .replace("page-width=\"612\" page-height=\"792\"", "page-width=\"792\" page-height=\"612\"");
        assert!(source.contains("orientation=\"landscape\""));
        std::fs::write(&path, &source).unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.clone(), None, vec![]);
        let doc = app.doc().unwrap();
        doc.editing = Some(doc.sheet.regions[0].id);
        doc.finish_editing();
        app.close_tab(0);
        assert!(app.docs.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);

        app.open(rel);
        let doc = app.doc().unwrap();
        doc.editing = Some(doc.sheet.regions[0].id);
        doc.focus_edit = true;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut insert = Some(" revised".into());
            let mut open_matrix = false;
            crate::sheet_view::show(ui, &mut app.docs[0], &root, &app.theme, &mut insert, true, &mut open_matrix);
        });
        out.textures_delta.clear();
        assert!(app.docs[0].editing.is_some() && app.docs[0].needs_save);
        app.close_tab(0);
        assert!(app.docs.is_empty());
        assert_eq!(vault::load(&path).unwrap().regions[0].text, "Original revised");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn image_command_inserts_png_at_the_crosshair() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx);
        let mut app = App::new(&creation, PathBuf::from(""), None, vec![]);
        let mut doc = Doc::new("picture-test.calc".into(), Sheet::default());
        doc.crosshair = egui::pos2(51.0, 79.0);
        app.docs = vec![doc];
        app.active = 0;
        let path = std::env::temp_dir().join(format!("calcnote-picture-{}.bmp", std::process::id()));
        image::RgbImage::from_pixel(800, 400, image::Rgb([25, 50, 75])).save(&path).unwrap();
        app.insert_picture(&path);
        std::fs::remove_file(path).unwrap();
        let doc = &app.docs[0];
        let region = &doc.sheet.regions[0];
        assert_eq!((region.kind, region.x, region.y), (Kind::Image, 51.0, 79.0));
        let spec = region.image.as_ref().unwrap();
        assert!((spec.w - 420.0).abs() < 1e-4);
        assert!((spec.h - 210.0).abs() < 1e-4);
        assert!(crate::xmcd::base64_decode(&spec.png_b64).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(doc.needs_save && doc.is_selected(region.id));
    }

    #[test]
    fn function_dialog_inserts_at_the_math_cursor_or_crosshair() {
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, PathBuf::from(""), None, vec![]);
        app.docs = vec![Doc::new("function-test.calc".into(), Sheet::default())];
        app.active = 0;
        app.theme.apply(&ctx);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let frame = |app: &mut App, events| {
            let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                app.shortcuts(ui.ctx());
                app.chrome(ui);
            });
            output.textures_delta.clear();
        };

        let id = app.doc().unwrap().insert(Kind::Math, "");
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("1+".into())]);
        frame(&mut app, vec![key(Key::E, Modifiers::COMMAND)]);
        assert!(app.func_dialog);
        frame(&mut app, vec![egui::Event::Text("cspline".into())]);
        assert_eq!(app.func_search, "cspline");
        assert_eq!(app.doc().unwrap().sheet.get(id).unwrap().text, "1 + ▪");
        frame(&mut app, vec![key(Key::Enter, Modifiers::NONE)]);
        frame(&mut app, vec![]);
        assert!(!app.func_dialog);
        let doc = app.doc().unwrap();
        let (editing_id, editor) = doc.math_editor.as_ref().unwrap();
        assert_eq!(*editing_id, id);
        assert_eq!(editor.to_source(), "1 + cspline(▪, vy)");
        assert_eq!(editor.selected_node(), Some(&EditNode::Placeholder));

        doc.editing = None;
        doc.math_editor = None;
        doc.last_edit = Some((id, 0));
        doc.crosshair = egui::pos2(100.0, 120.0);
        frame(&mut app, vec![key(Key::E, Modifiers::COMMAND)]);
        frame(&mut app, vec![key(Key::Enter, Modifiers::NONE)]);
        frame(&mut app, vec![]);
        let doc = app.doc().unwrap();
        let (new_id, editor) = doc.math_editor.as_ref().unwrap();
        let region = doc.sheet.get(*new_id).unwrap();
        assert_ne!(*new_id, id);
        assert_eq!((region.x, region.y), (100.0, 120.0));
        assert_eq!(editor.to_source(), "cspline(▪, vy)");
        assert_eq!(editor.selected_node(), Some(&EditNode::Placeholder));
    }

    #[test]
    fn switch_vault_saves_dirty_doc_and_loads_target_vault() {
        let root = std::env::temp_dir().join(format!("calcnote-vault-switch-{}", std::process::id()));
        let v1 = root.join("VaultA");
        let v2 = root.join("VaultB");
        std::fs::create_dir_all(&v1).unwrap();
        std::fs::create_dir_all(&v2).unwrap();
        let mut s1 = Sheet::default();
        s1.add(Kind::Math, 20.0, 20.0, "a := 1");
        vault::save(&v1.join("alpha.calc"), &s1).unwrap();
        let mut s2 = Sheet::default();
        s2.add(Kind::Math, 20.0, 20.0, "b := 42");
        vault::save(&v2.join("beta.calc"), &s2).unwrap();

        let creation = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = App::new(&creation, v1.clone(), None, vec![]);
        assert_eq!(app.files, vec![PathBuf::from("alpha.calc")]);
        app.docs[0].sheet.regions[0].text = "a := 99".into();
        app.docs[0].changed();

        assert!(app.switch_vault(v2.clone(), false));
        assert_eq!(app.vault, v2);
        assert_eq!(app.files, vec![PathBuf::from("beta.calc")]);
        assert_eq!(app.docs.len(), 1);
        assert_eq!(app.docs[0].rel, PathBuf::from("beta.calc"));
        // Dirty edits in VaultA were saved before switching.
        assert_eq!(vault::load(&v1.join("alpha.calc")).unwrap().regions[0].text, "a := 99");
        // Both vaults are tracked in recent list with active VaultB first.
        assert_eq!(app.vault_registry.recent.len(), 2);
        assert_eq!(app.vault_registry.recent[0], v2);

        // Removing the currently active vault switches to the next vault and removes the old one.
        app.remove_recent_vault(&v2);
        assert_eq!(app.vault, v1);
        assert_eq!(app.vault_registry.recent, vec![v1.clone()]);

        let _ = std::fs::remove_dir_all(&root);
    }
}

pub fn sheet_area(app: &mut App, ui: &mut egui::Ui) {
    let typing_allowed = !app.modal_open() && !app.vault_focus;
    let th = app.theme.clone();
    let mut open_matrix = false;

    if app.split_panes.len() < 2 {
        let mut pending = app.pending_insert.take();
        app.draw_pane(ui, app.active, &mut pending, typing_allowed, &mut open_matrix);
        app.pending_insert = pending;
        if open_matrix {
            app.matrix_dialog = Some(("2".into(), "2".into(), true));
        }
        return;
    }

    let full_rect = ui.available_rect_before_wrap();
    let n = app.split_panes.len();
    let pane_w = (full_rect.width() / n as f32).max(160.0);
    let pointer_pressed = ui.input(|i| i.pointer.any_pressed());
    let pointer_pos = ui.input(|i| i.pointer.interact_pos());

    let doc_titles: Vec<String> = app.docs.iter().map(|d| d.title()).collect();
    let panes_snapshot = app.split_panes.clone();
    let mut focus_pane: Option<usize> = None;
    let mut close_pane_idx: Option<usize> = None;
    let mut change_pane_doc: Option<(usize, usize)> = None;
    let mut want_split = false;

    for (pane_idx, &doc_idx) in panes_snapshot.iter().enumerate() {
        let x0 = full_rect.min.x + pane_idx as f32 * pane_w;
        let x1 = if pane_idx + 1 == n { full_rect.max.x } else { x0 + pane_w };
        let pane_rect = egui::Rect::from_min_max(egui::pos2(x0, full_rect.min.y), egui::pos2(x1, full_rect.max.y));

        if pane_idx > 0 {
            ui.painter().line_segment(
                [egui::pos2(x0, full_rect.min.y), egui::pos2(x0, full_rect.max.y)],
                egui::Stroke::new(1.0, th.border),
            );
        }

        if pointer_pressed && pointer_pos.is_some_and(|p| pane_rect.contains(p)) {
            focus_pane = Some(pane_idx);
        }
        let is_active_pane = pane_idx == app.active_pane;

        // Top accent indicator strip for the focused pane.
        let strip_col = if is_active_pane { th.accent } else { th.border };
        ui.painter().line_segment(
            [egui::pos2(x0, full_rect.min.y + 1.0), egui::pos2(x1, full_rect.min.y + 1.0)],
            egui::Stroke::new(if is_active_pane { 2.0 } else { 1.0 }, strip_col),
        );

        let header_h = 26.0;
        let header_rect = egui::Rect::from_min_max(
            egui::pos2(x0 + 2.0, full_rect.min.y + 2.0),
            egui::pos2(x1 - 2.0, full_rect.min.y + header_h),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(header_rect)
                .id_salt(("split_hdr", pane_idx)),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(6.0);
                    let cur_title = doc_titles.get(doc_idx).map(String::as_str).unwrap_or("Worksheet");
                    ui.menu_button(
                        egui::RichText::new(format!("{cur_title} ▾"))
                            .size(12.5)
                            .color(if is_active_pane { th.text } else { th.muted }),
                        |ui| {
                            for (di, t) in doc_titles.iter().enumerate() {
                                let in_other = panes_snapshot
                                    .iter()
                                    .enumerate()
                                    .any(|(oi, &od)| oi != pane_idx && od == di);
                                let resp = ui.add_enabled(!in_other, egui::Button::selectable(di == doc_idx, t));
                                if resp.clicked() {
                                    change_pane_doc = Some((pane_idx, di));
                                    ui.close();
                                }
                            }
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        if ui
                            .add(egui::Button::new(egui::RichText::new("×").size(13.0).color(th.muted)).frame(false))
                            .on_hover_text("Close split pane")
                            .clicked()
                        {
                            close_pane_idx = Some(pane_idx);
                        }
                        if ui
                            .add(egui::Button::new(egui::RichText::new("◫").size(13.0).color(th.muted)).frame(false))
                            .on_hover_text("Split right")
                            .clicked()
                        {
                            want_split = true;
                        }
                    });
                });
            },
        );
        ui.painter().line_segment(
            [egui::pos2(x0, full_rect.min.y + header_h), egui::pos2(x1, full_rect.min.y + header_h)],
            egui::Stroke::new(1.0, th.border),
        );

        let body_rect = egui::Rect::from_min_max(
            egui::pos2(x0 + 1.0, full_rect.min.y + header_h + 1.0),
            egui::pos2(x1, full_rect.max.y),
        );
        let mut pane_pending = if is_active_pane { app.pending_insert.take() } else { None };
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(body_rect)
                .id_salt(("split_body", pane_idx)),
            |ui| {
                ui.set_clip_rect(body_rect);
                app.draw_pane(ui, doc_idx, &mut pane_pending,
                    typing_allowed && (is_active_pane || focus_pane == Some(pane_idx)), &mut open_matrix);
            },
        );
        if is_active_pane {
            app.pending_insert = pane_pending;
        }
    }

    // Reserve full rect so parent layout knows space was used.
    ui.allocate_rect(full_rect, egui::Sense::hover());

    if let Some(pi) = focus_pane {
        if pi < app.split_panes.len() {
            app.active_pane = pi;
            app.active = app.split_panes[pi];
        }
    }
    if let Some((pi, di)) = change_pane_doc {
        if pi < app.split_panes.len() && di < app.docs.len() {
            if let Some(existing) = app.split_panes.iter().position(|&d| d == di) {
                app.active_pane = existing;
                app.active = di;
            } else {
                app.split_panes[pi] = di;
                app.active_pane = pi;
                app.active = di;
            }
        }
    }
    if let Some(pi) = close_pane_idx {
        app.close_pane(pi);
    }
    if want_split {
        app.split_right(None);
    }
    if open_matrix {
        app.matrix_dialog = Some(("2".into(), "2".into(), true));
    }
}

fn resolve_open_target(vault: &Path, path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };
    let canon_vault = std::fs::canonicalize(vault).unwrap_or_else(|_| vault.to_path_buf());
    let canon_path = std::fs::canonicalize(&abs).unwrap_or_else(|_| abs.clone());
    if let Ok(rel) = canon_path.strip_prefix(&canon_vault) {
        return rel.to_path_buf();
    }
    #[cfg(target_os = "windows")]
    {
        let norm = |p: &Path| {
            let s = p.to_string_lossy().replace('/', "\\");
            s.strip_prefix(r"\\?\").unwrap_or(&s).trim_end_matches('\\').to_string()
        };
        let v_str = norm(&canon_vault);
        let p_str = norm(&canon_path);
        let prefix = format!("{}\\", v_str.to_lowercase());
        if p_str.to_lowercase().starts_with(&prefix) {
            return PathBuf::from(&p_str[prefix.len()..]);
        }
    }
    canon_path
}

#[cfg(test)]
mod open_target_tests {
    use super::*;

    #[test]
    fn resolve_open_target_distinguishes_vault_and_external_paths() {
        let root = std::env::temp_dir().join(format!("calcnote-open-target-{}", std::process::id()));
        let vault = root.join("Vault");
        let inside = vault.join("Sub").join("inside.calc");
        let outside = root.join("outside.calc");
        std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
        std::fs::write(&inside, b"{}").unwrap();
        std::fs::write(&outside, b"{}").unwrap();

        assert_eq!(resolve_open_target(&vault, &inside), PathBuf::from("Sub").join("inside.calc"));
        let ext = resolve_open_target(&vault, &outside);
        assert!(ext.is_absolute());
        assert_eq!(ext.file_name(), outside.file_name());

        let _ = std::fs::remove_dir_all(&root);
    }
}
