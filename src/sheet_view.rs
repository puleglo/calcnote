//! The worksheet page: free-form regions you click to place, type into, drag and delete.

use crate::editor::{self, EditState, EditorEvent, EditorLayout};
use crate::model::{self, Calc, Kind, PlotKind, Region, Sheet};
use crate::render::{self, Typesetter};
use crate::theme::Theme;
use crate::{plot, vault};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, EventFilter, FontFamily, FontId, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, TextEdit,
    UiBuilder, pos2, vec2,
    text::{CCursor, LayoutJob},
    text_selection::CCursorRange,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const MATH_SIZE: f32 = 17.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Sheet,
    WordPreview,
}

pub struct Doc {
    pub rel: PathBuf,
    pub sheet: Sheet,
    pub calc: Calc,
    pub needs_calc: bool,
    recalc_after_load: bool,
    pub needs_save: bool,
    pub autosave_failed: bool,
    pub undo: Vec<Vec<Region>>,
    pub redo: Vec<Vec<Region>>,
    pub crosshair: Pos2,
    pub selected: Option<u64>,
    pub multi_selected: HashSet<u64>,
    pub marquee: Option<(Pos2, Pos2)>,
    marquee_base: HashSet<u64>,
    pub editing: Option<u64>,
    pub math_editor: Option<(u64, EditState)>,
    pub focus_edit: bool,
    /// The region last typed in and where its cursor was, so palette buttons can insert there.
    pub last_edit: Option<(u64, usize)>,
    pub scroll_to: Option<f32>,
    pub region_sizes: HashMap<u64, egui::Vec2>,
    pub textures: HashMap<u64, egui::TextureHandle>,
    failed_textures: HashSet<u64>,
    pub disk_mtime: Option<std::time::SystemTime>,
    pub base_dir: Option<PathBuf>,
    pub calc_rev: u64,
    pub view_mode: ViewMode,
    pub preview_gost: bool,
    pub preview_zoom: f32,
    pub preview_editing: Option<u64>,
    pub preview_focus: bool,
    pub preview_textures: HashMap<u64, (u64, Option<egui::TextureHandle>)>,
}

impl Doc {
    pub fn new(rel: PathBuf, sheet: Sheet) -> Doc {
        // Start the red cross just below the last region.
        let bottom = sheet
            .regions
            .iter()
            .map(|r| {
                r.y + r
                    .plot
                    .as_ref()
                    .map(|p| p.h)
                    .or_else(|| r.image.as_ref().map(|im| im.h.max(24.0)))
                    .unwrap_or(40.0)
            })
            .fold(0.0f32, f32::max);
        let cross_y = if sheet.regions.is_empty() { 40.0 } else { ((bottom + 30.0) / 4.0).round() * 4.0 };
        let (calc, needs_calc, calc_rev) = match sheet.cache.as_ref().and_then(|c| c.to_calc(&sheet)) {
            Some(cached) => (cached, false, 1),
            None => (Calc::default(), true, 0),
        };
        Doc {
            rel,
            sheet,
            calc,
            needs_calc,
            recalc_after_load: needs_calc,
            needs_save: false,
            autosave_failed: false,
            undo: vec![],
            redo: vec![],
            crosshair: pos2(40.0, cross_y),
            selected: None,
            multi_selected: HashSet::new(),
            marquee: None,
            marquee_base: HashSet::new(),
            editing: None,
            math_editor: None,
            focus_edit: false,
            last_edit: None,
            scroll_to: None,
            region_sizes: HashMap::new(),
            textures: HashMap::new(),
            failed_textures: HashSet::new(),
            disk_mtime: None,
            base_dir: None,
            calc_rev,
            view_mode: ViewMode::Sheet,
            preview_gost: true,
            preview_zoom: 1.0,
            preview_editing: None,
            preview_focus: false,
            preview_textures: HashMap::new(),
        }
    }
    pub fn title(&self) -> String {
        vault::title_of(&self.rel)
    }
    pub fn snapshot(&mut self) {
        self.undo.push(self.sheet.regions.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn changed(&mut self) {
        self.needs_calc = true;
        self.needs_save = true;
        self.autosave_failed = false;
    }

    pub fn finish_editing(&mut self) {
        if let Some(id) = self.editing {
            let size = self.region_sizes.get(&id).copied().unwrap_or(vec2(40.0, 24.0));
            commit_region(self, id, CommitCrosshair::Keep, size);
        }
    }

    pub fn append_in_preview(&mut self, kind: Kind, text: &str) -> u64 {
        self.snapshot();
        let bottom = self.sheet.regions.iter().map(|r| {
            r.y + self.region_sizes.get(&r.id).map(|s| s.y)
                .or_else(|| r.plot.as_ref().map(|p| p.h))
                .or_else(|| r.image.as_ref().map(|p| p.h))
                .unwrap_or(40.0)
        }).fold(0.0, f32::max);
        let id = self.sheet.add(kind, 25.0, bottom + 20.0, text);
        self.changed();
        self.preview_editing = Some(id);
        self.preview_focus = true;
        id
    }

    pub fn insert_in_view(&mut self, kind: Kind, text: &str) -> u64 {
        match self.view_mode {
            ViewMode::Sheet => self.insert(kind, text),
            ViewMode::WordPreview => self.append_in_preview(kind, text),
        }
    }
    pub fn recalc(&mut self) {
        self.calc = if std::mem::take(&mut self.recalc_after_load) {
            model::calculate_after_load(&self.sheet, self.base_dir.clone())
        } else {
            model::calculate_in_dir(&self.sheet, self.base_dir.clone())
        };
        let had_matching_cache = self
            .sheet
            .cache
            .as_ref()
            .is_some_and(|c| c.hash == self.sheet.content_hash());
        self.sheet.cache = model::SheetCache::from_calc(&self.sheet, &self.calc);
        // Persist newly generated cache for native `.calc` files so subsequent opens are instant.
        if !had_matching_cache
            && self.sheet.cache.is_some()
            && self.rel.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(vault::EXT))
        {
            self.needs_save = true;
        }
        self.needs_calc = false;
        self.calc_rev = self.calc_rev.wrapping_add(1);
        self.preview_textures.clear();
    }

    pub fn request_recalc(&mut self) {
        self.recalc_after_load = false;
        self.needs_calc = true;
    }

    pub fn reload_sheet(&mut self, sheet: Sheet) {
        self.sheet = sheet;
        self.recalc_after_load = true;
        self.needs_calc = true;
    }

    pub fn cut_selected(&mut self) -> Vec<Region> {
        let regions = self.sheet.order().into_iter()
            .filter(|&id| self.is_selected(id))
            .filter_map(|id| self.sheet.get(id).cloned()).collect::<Vec<_>>();
        if !regions.is_empty() {
            self.delete_selected();
            self.recalc();
        }
        regions
    }

    pub fn paste_regions(&mut self, regions: Vec<Region>) {
        if regions.is_empty() { return; }
        self.snapshot();
        self.clear_selection();
        let x = regions.iter().map(|r| r.x).fold(f32::INFINITY, f32::min);
        let y = regions.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
        let mut id = self.sheet.next_id();
        for mut region in regions {
            region.id = id;
            region.x = self.crosshair.x + (region.x - x);
            region.y = self.crosshair.y + (region.y - y);
            self.textures.remove(&id);
            self.failed_textures.remove(&id);
            self.multi_selected.insert(id);
            self.selected.get_or_insert(id);
            self.sheet.regions.push(region);
            id += 1;
        }
        self.changed();
        self.recalc();
    }
    pub fn is_selected(&self, id: u64) -> bool {
        self.selected == Some(id) || self.multi_selected.contains(&id)
    }
    pub fn has_selection(&self) -> bool {
        self.selected.is_some() || !self.multi_selected.is_empty()
    }
    pub fn selected_ids(&self) -> Vec<u64> {
        let mut ids = Vec::new();
        for r in &self.sheet.regions {
            if self.is_selected(r.id) {
                ids.push(r.id);
            }
        }
        ids
    }
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.multi_selected.clear();
        self.marquee = None;
        self.marquee_base.clear();
    }
    pub fn select_only(&mut self, id: u64) {
        self.multi_selected.clear();
        self.multi_selected.insert(id);
        self.selected = Some(id);
    }
    pub fn toggle_select(&mut self, id: u64) {
        if self.multi_selected.is_empty() {
            if let Some(prev) = self.selected {
                self.multi_selected.insert(prev);
            }
        }
        if self.multi_selected.contains(&id) {
            self.multi_selected.remove(&id);
            if self.selected == Some(id) {
                self.selected = self.sheet.regions.iter().find(|r| self.multi_selected.contains(&r.id)).map(|r| r.id);
            }
        } else {
            self.multi_selected.insert(id);
            self.selected = Some(id);
        }
    }
    pub fn select_all(&mut self) {
        self.multi_selected.clear();
        for r in &self.sheet.regions {
            self.multi_selected.insert(r.id);
        }
        self.selected = self.sheet.regions.first().map(|r| r.id);
    }
    pub fn select_in_rect(&mut self, sheet_rect: Rect, base: &HashSet<u64>) {
        self.multi_selected = base.clone();
        for r in &self.sheet.regions {
            let fallback = match r.kind {
                Kind::Plot => r.plot.as_ref().map(|p| vec2(p.w, p.h)).unwrap_or(vec2(380.0, 240.0)),
                Kind::Image => r.image.as_ref().map(|im| vec2(im.w.max(24.0), im.h.max(24.0))).unwrap_or(vec2(120.0, 80.0)),
                Kind::Text => vec2(r.width.unwrap_or(180.0), 22.0),
                Kind::Math => vec2(40.0, 24.0),
            };
            let sz = self.region_sizes.get(&r.id).copied().unwrap_or(fallback);
            let r_rect = Rect::from_min_size(pos2(r.x, r.y), sz);
            if r_rect.intersects(sheet_rect) {
                self.multi_selected.insert(r.id);
            }
        }
        self.selected = self.sheet.regions.iter().find(|r| self.multi_selected.contains(&r.id)).map(|r| r.id);
    }
    pub fn undo(&mut self) {
        if let Some(r) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.sheet.regions, r));
            self.editing = None;
            self.math_editor = None;
            self.preview_editing = None;
            self.clear_selection();
            self.failed_textures.clear();
            self.textures.clear();
            self.changed();
        }
    }
    pub fn redo(&mut self) {
        if let Some(r) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.sheet.regions, r));
            self.editing = None;
            self.math_editor = None;
            self.preview_editing = None;
            self.clear_selection();
            self.failed_textures.clear();
            self.textures.clear();
            self.changed();
        }
    }
    /// Add a region at the red cross and start editing it.
    pub fn insert(&mut self, kind: Kind, text: &str) -> u64 {
        self.snapshot();
        let c = self.crosshair;
        let id = self.sheet.add(kind, c.x, c.y, text);
        self.select_only(id);
        match kind {
            Kind::Math => {
                self.editing = Some(id);
                self.math_editor = Some((id, EditState::from_source(text)));
                self.focus_edit = true;
            }
            Kind::Text => {
                self.editing = Some(id);
                self.math_editor = None;
                self.focus_edit = true;
            }
            Kind::Plot => {
                self.editing = None;
                self.math_editor = None;
                self.crosshair.y += model::PlotSpec::default().h + 40.0;
            }
            Kind::Image => {
                self.editing = None;
                self.math_editor = None;
            }
        }
        self.changed();
        id
    }

    pub fn prepare_function_insert(&mut self) {
        if self.math_editor.as_ref().is_some_and(|(id, _)| self.sheet.get(*id).is_some()) {
            return;
        }
        if let Some(id) = self.editing {
            commit_region(self, id, CommitCrosshair::Keep, vec2(40.0, 24.0));
        }
        self.insert(Kind::Math, "");
    }

    pub fn delete(&mut self, id: u64) {
        self.snapshot();
        self.sheet.regions.retain(|r| r.id != id);
        self.textures.remove(&id);
        self.failed_textures.remove(&id);
        self.multi_selected.remove(&id);
        if self.selected == Some(id) {
            self.selected = self.sheet.regions.iter().find(|r| self.multi_selected.contains(&r.id)).map(|r| r.id);
        }
        if self.editing == Some(id) {
            self.editing = None;
            self.math_editor = None;
        }
        self.changed();
    }
    pub fn delete_selected(&mut self) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        let id_set: HashSet<u64> = ids.into_iter().collect();
        self.snapshot();
        self.sheet.regions.retain(|r| !id_set.contains(&r.id));
        for id in &id_set {
            self.textures.remove(id);
            self.failed_textures.remove(id);
            if self.editing == Some(*id) {
                self.editing = None;
                self.math_editor = None;
            }
        }
        self.clear_selection();
        self.changed();
    }
    pub fn duplicate_selected(&mut self) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        let id_set: HashSet<u64> = ids.into_iter().collect();
        let clones: Vec<Region> = self.sheet.regions.iter().filter(|r| id_set.contains(&r.id)).cloned().collect();
        if clones.is_empty() {
            return;
        }
        self.snapshot();
        self.multi_selected.clear();
        self.selected = None;
        for r in clones {
            let nid = self.sheet.next_id();
            self.sheet.regions.push(Region { id: nid, x: r.x + 24.0, y: r.y + 24.0, ..r });
            self.multi_selected.insert(nid);
            if self.selected.is_none() {
                self.selected = Some(nid);
            }
        }
        self.changed();
    }
    pub fn error_count(&self) -> usize {
        self.calc.results.values().filter(|r| r.error.is_some()).count()
    }

    /// Push overlapping regions downward in reading order so nothing covers another region.
    /// Returns the number of moved regions.
    pub fn separate_regions(&mut self) -> usize {
        if let Some(eid) = self.editing.take() {
            if let Some((mid, ed)) = self.math_editor.take() {
                let src = ed.to_source();
                if let Some(r) = self.sheet.get_mut(mid) {
                    r.text = src;
                }
            }
            if self.sheet.get(eid).is_some_and(|r| r.text.trim().is_empty() && !matches!(r.kind, Kind::Plot | Kind::Image)) {
                self.sheet.regions.retain(|r| r.id != eid);
                self.multi_selected.remove(&eid);
                if self.selected == Some(eid) {
                    self.selected = self.sheet.regions.iter().find(|r| self.multi_selected.contains(&r.id)).map(|r| r.id);
                }
            }
        }
        let order = self.sheet.order();
        if order.len() < 2 {
            return 0;
        }
        let mut placed: Vec<(u64, f32, f32, f32, f32)> = Vec::with_capacity(order.len());
        let mut new_ys: Vec<(u64, f32)> = Vec::new();
        let pad_x = 8.0f32;
        let pad_y = 10.0f32;

        for id in order {
            let Some(r) = self.sheet.get(id) else { continue };
            let fallback = match r.kind {
                Kind::Plot => r.plot.as_ref().map(|p| vec2(p.w, p.h)).unwrap_or(vec2(380.0, 240.0)),
                Kind::Image => r.image.as_ref().map(|im| vec2(im.w.max(24.0), im.h.max(24.0))).unwrap_or(vec2(120.0, 80.0)),
                Kind::Text => vec2(r.width.unwrap_or(240.0), 22.0),
                Kind::Math => vec2(160.0, 24.0),
            };
            let sz = self.region_sizes.get(&id).copied().unwrap_or(fallback);
            let w = sz.x.max(24.0);
            let h = sz.y.max(18.0);
            let mut y = r.y;

            loop {
                let mut pushed = false;
                for &(_, px, py, pw, ph) in &placed {
                    let overlap_x = r.x < px + pw + pad_x && r.x + w + pad_x > px;
                    let overlap_y = y < py + ph + pad_y && y + h + pad_y > py;
                    if overlap_x && overlap_y {
                        let next_y = (((py + ph + pad_y) / 4.0).ceil()) * 4.0;
                        if next_y > y {
                            y = next_y;
                            pushed = true;
                        }
                    }
                }
                if !pushed {
                    break;
                }
            }

            if (y - r.y).abs() > 0.5 {
                new_ys.push((id, y));
            }
            placed.push((id, r.x, y, w, h));
        }

        if new_ys.is_empty() {
            return 0;
        }
        self.snapshot();
        let moved = new_ys.len();
        for (id, y) in new_ys {
            if let Some(r) = self.sheet.get_mut(id) {
                r.y = y;
            }
        }
        self.changed();
        moved
    }
}

#[derive(Clone, Copy)]
enum CommitCrosshair {
    Keep,
    Below,
    Tab(bool),
}

enum Act {
    Select(u64),
    ToggleSelect(u64),
    SelectAll,
    ClearSelection,
    MarqueeStart(Pos2, bool),
    MarqueeUpdate(Pos2),
    MarqueeEnd,
    Cursor(u64, usize),
    Edit(u64, Pos2, Option<Pos2>),
    Move(u64, egui::Vec2),
    DragStart,
    DragEnd,
    Commit(u64, CommitCrosshair),
    Delete(u64),
    DeleteSelected,
    Duplicate(u64),
    DuplicateSelected,
    SetText(u64, String),
    SetWidth(u64, Option<f32>),
    SetPosAndWidth(u64, f32, Option<f32>),
    SetPlot(u64, model::PlotSpec),
    SetPlotView(u64, f32, f32),
    SetImage(u64, model::ImageSpec),
    Crosshair(Pos2),
    Clipboard(u64, crate::app::Cmd),
    Snapshot,
}

fn decode_png_texture(
    ctx: &egui::Context,
    textures: &mut HashMap<u64, egui::TextureHandle>,
    failed: &mut HashSet<u64>,
    region_id: u64,
    png_b64: &str,
) -> Option<egui::TextureHandle> {
    if let Some(tex) = textures.get(&region_id) {
        return Some(tex.clone());
    }
    if failed.contains(&region_id) {
        return None;
    }
    let decoded = (|| -> Option<egui::TextureHandle> {
        let bytes = crate::xmcd::base64_decode(png_b64).ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        let rgba = img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        if size[0] == 0 || size[1] == 0 {
            return None;
        }
        let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        Some(ctx.load_texture(format!("region_tex_{region_id}"), color_img, egui::TextureOptions::LINEAR))
    })();
    match decoded {
        Some(tex) => {
            textures.insert(region_id, tex.clone());
            Some(tex)
        }
        None => {
            failed.insert(region_id);
            None
        }
    }
}

fn find_closing_marker(s: &str, marker: &str) -> Option<usize> {
    let mut off = 0usize;
    while let Some(pos) = s[off..].find(marker) {
        let idx = off + pos;
        let inner = &s[..idx];
        if !inner.is_empty() && !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace) {
            if marker == "*" {
                let bytes = s.as_bytes();
                let prev_star = idx > 0 && bytes[idx - 1] == b'*';
                let next_star = bytes.get(idx + 1) == Some(&b'*');
                if !prev_star && !next_star {
                    return Some(idx);
                }
            } else {
                return Some(idx);
            }
        }
        off = idx + marker.len();
    }
    None
}

fn parse_rich_spans(s: &str, bold: bool, italic: bool, out: &mut Vec<(String, bool, bool)>) {
    let mut plain = String::new();
    let mut i = 0usize;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with("***") {
            if let Some(end) = find_closing_marker(&rest[3..], "***") {
                if !plain.is_empty() {
                    out.push((std::mem::take(&mut plain), bold, italic));
                }
                parse_rich_spans(&rest[3..3 + end], true, true, out);
                i += 3 + end + 3;
                continue;
            }
        } else if rest.starts_with("**") {
            if let Some(end) = find_closing_marker(&rest[2..], "**") {
                if !plain.is_empty() {
                    out.push((std::mem::take(&mut plain), bold, italic));
                }
                parse_rich_spans(&rest[2..2 + end], true, italic, out);
                i += 2 + end + 2;
                continue;
            }
        } else if rest.starts_with('*') {
            if let Some(end) = find_closing_marker(&rest[1..], "*") {
                if !plain.is_empty() {
                    out.push((std::mem::take(&mut plain), bold, italic));
                }
                parse_rich_spans(&rest[1..1 + end], bold, true, out);
                i += 1 + end + 1;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        plain.push(ch);
        i += ch.len_utf8();
    }
    if !plain.is_empty() {
        out.push((plain, bold, italic));
    }
}

fn text_job(text: &str, max_width: Option<f32>, th: &Theme) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.map(|w| w.max(60.0)).unwrap_or(f32::INFINITY);
    let bold_color = if th.dark { Color32::WHITE } else { Color32::BLACK };
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let nl = if i + 1 < lines.len() { "\n" } else { "" };
        let (prefix, body, size, base_color) = if let Some((level, h)) = model::text_heading(line) {
            let size = match level { 1 => 22.0, 2 => 17.5, _ => 16.5 };
            ("", h, size, th.text)
        } else if let Some(b) = line.strip_prefix("- ") {
            ("•  ", b, 14.5, th.text)
        } else {
            ("", *line, 14.5, th.muted)
        };
        let make_fmt = |is_bold: bool, is_italic: bool| egui::TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            color: if is_bold { bold_color } else { base_color },
            italics: is_italic,
            line_height: Some(size * 1.3),
            ..Default::default()
        };
        if !prefix.is_empty() {
            job.append(prefix, 0.0, make_fmt(false, false));
        }
        let mut spans = Vec::new();
        parse_rich_spans(body, false, false, &mut spans);
        if spans.is_empty() {
            if !nl.is_empty() {
                job.append(nl, 0.0, make_fmt(false, false));
            }
        } else {
            let last_idx = spans.len() - 1;
            for (idx, (seg, is_bold, is_italic)) in spans.into_iter().enumerate() {
                let text_piece = if idx == last_idx && !nl.is_empty() {
                    format!("{seg}{nl}")
                } else {
                    seg
                };
                job.append(&text_piece, 0.0, make_fmt(is_bold, is_italic));
            }
        }
    }
    job
}

fn insert_at(text: &mut String, char_idx: usize, ins: &str) -> usize {
    let (before, after) = match ins.find('‸') {
        Some(p) => (&ins[..p], &ins[p + '‸'.len_utf8()..]),
        None => (ins, ""),
    };
    let byte = text.char_indices().nth(char_idx).map(|(b, _)| b).unwrap_or(text.len());
    text.insert_str(byte, &format!("{before}{after}"));
    char_idx + before.chars().count()
}

fn paint_text_resize_handles(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    frame_rect: Rect,
    region_id: u64,
    region_x: f32,
    current_width: Option<f32>,
    fallback_w: f32,
    th: &Theme,
    acts: &mut Vec<Act>,
) -> bool {
    let mut busy = false;
    let base_w = current_width.unwrap_or(fallback_w).max(60.0);
    let specs = [
        ("r", pos2(frame_rect.max.x, frame_rect.center().y), egui::CursorIcon::ResizeHorizontal, false),
        ("l", pos2(frame_rect.min.x, frame_rect.center().y), egui::CursorIcon::ResizeHorizontal, true),
        ("br", pos2(frame_rect.max.x, frame_rect.max.y), egui::CursorIcon::ResizeNwSe, false),
    ];
    for (tag, center, cursor, is_left) in specs {
        let hit = Rect::from_center_size(center, vec2(14.0, 14.0));
        let hr = ui.interact(hit, Id::unique(("text_sq", region_id, tag)), Sense::click_and_drag());
        let active = hr.hovered() || hr.dragged();
        if active {
            ui.ctx().set_cursor_icon(cursor);
            busy = true;
        }
        let sq = Rect::from_center_size(center, vec2(8.0, 8.0));
        let fill = if active { th.accent } else { th.page };
        painter.rect(sq, CornerRadius::same(1), fill, Stroke::new(1.5, th.accent), egui::StrokeKind::Outside);
        if hr.double_clicked() {
            acts.push(Act::SetWidth(region_id, None));
        } else {
            if hr.drag_started() {
                acts.push(Act::DragStart);
            }
            if hr.dragged() && hr.drag_delta().x.abs() > 0.0 {
                let dx = hr.drag_delta().x;
                if is_left {
                    let max_dx = (base_w - 60.0).max(0.0);
                    let clamped_dx = dx.clamp(-region_x, max_dx);
                    let new_x = (region_x + clamped_dx).max(0.0);
                    let new_w = (base_w - clamped_dx).max(60.0);
                    acts.push(Act::SetPosAndWidth(region_id, new_x, Some(new_w)));
                } else {
                    acts.push(Act::SetWidth(region_id, Some((base_w + dx).max(60.0))));
                }
            }
            if hr.drag_stopped() {
                acts.push(Act::DragEnd);
            }
        }
    }
    busy
}

fn measure_editor_layout(
    ctx: &egui::Context,
    pos: Pos2,
    ed: &EditState,
    res: Option<&model::RegionResult>,
    dec: usize,
    pal: &render::Palette,
    th: &Theme,
) -> EditorLayout {
    let probe = egui::Painter::new(
        ctx.clone(),
        egui::LayerId::new(egui::Order::Background, Id::unique("__calcnote_ed_probe")),
        Rect::from_min_size(pos2(-99999.0, -99999.0), vec2(0.0, 0.0)),
    );
    editor::layout_and_paint(
        &probe,
        pos,
        ed,
        res.and_then(|x| x.shown.as_ref()),
        res.and_then(|x| x.sym_shown.as_ref()),
        res.and_then(|x| x.error.as_deref()),
        dec,
        MATH_SIZE,
        pal,
        th,
        false,
    )
}

fn commit_region(doc: &mut Doc, id: u64, cross: CommitCrosshair, size: egui::Vec2) {
    doc.editing = None;
    if doc.math_editor.as_ref().is_some_and(|(mid, _)| *mid == id) {
        doc.math_editor = None;
    }
    let empty = doc
        .sheet
        .get(id)
        .map(|r| !matches!(r.kind, Kind::Plot | Kind::Image) && r.text.trim().is_empty())
        .unwrap_or(false);
    if empty {
        doc.sheet.regions.retain(|r| r.id != id);
        doc.multi_selected.remove(&id);
        if doc.selected == Some(id) {
            doc.selected = None;
        }
        doc.changed();
    } else if let Some(r) = doc.sheet.get(id).cloned() {
        match cross {
            CommitCrosshair::Keep => {}
            CommitCrosshair::Below => {
                doc.crosshair = pos2(r.x, r.y + size.y.max(24.0) + 22.0);
                doc.clear_selection();
            }
            CommitCrosshair::Tab(forward) => {
                if forward {
                    let nx = r.x + size.x.max(24.0) + 40.0;
                    doc.crosshair = if nx > 680.0 {
                        pos2(40.0, r.y + size.y.max(24.0) + 22.0)
                    } else {
                        pos2((nx / 4.0).round() * 4.0, r.y)
                    };
                } else {
                    doc.crosshair = pos2(((r.x - 160.0).max(40.0) / 4.0).round() * 4.0, r.y);
                }
                doc.clear_selection();
            }
        }
    }
}

pub fn show(
    ui: &mut egui::Ui,
    doc: &mut Doc,
    vault: &Path,
    th: &Theme,
    pending_insert: &mut Option<String>,
    typing_allowed: bool,
    open_matrix: &mut bool,
) -> Option<crate::app::Cmd> {
    let ctx = ui.ctx().clone();
    let pal = th.palette();

    // Drop stale math_editor if its region disappeared (e.g. external edit).
    if let Some((mid, _)) = &doc.math_editor {
        if doc.sheet.get(*mid).is_none() {
            let mid = *mid;
            doc.math_editor = None;
            if doc.editing == Some(mid) {
                doc.editing = None;
            }
        }
    }

    // A palette button was pressed: reopen the last edited region if selected, or start a new one.
    if pending_insert.is_some() && doc.editing.is_none() {
        match doc.last_edit {
            Some((id, _)) if doc.sheet.get(id).is_some() && doc.selected == Some(id) => {
                let kind = doc.sheet.get(id).unwrap().kind;
                doc.editing = Some(id);
                if kind == Kind::Math {
                    let src = doc.sheet.get(id).unwrap().text.clone();
                    doc.math_editor = Some((id, EditState::from_source(&src)));
                }
                doc.focus_edit = true;
            }
            _ => {
                doc.insert(Kind::Math, "");
                doc.last_edit = None;
            }
        }
    }
    if pending_insert.is_some() {
        if let Some((mid, ed)) = &mut doc.math_editor {
            let mid = *mid;
            let ins = pending_insert.take().unwrap();
            let ev = ed.insert_snippet(&ins);
            let src = ed.to_source();
            if let Some(r) = doc.sheet.get_mut(mid) {
                r.text = src;
            }
            if ev == EditorEvent::Changed {
                doc.changed();
            }
            doc.focus_edit = true;
        }
    }

    // Handle active 2D math editor input before calculation so `= result` updates on the same frame.
    if let Some((mid, _)) = &doc.math_editor {
        let mid = *mid;
        let ed_id = Id::unique(("math_ed", doc.rel.clone(), mid));
        let other_focused = ctx.memory(|m| m.focused().is_some_and(|f| f != ed_id));
        if ui.is_enabled() && other_focused && !doc.focus_edit {
            let sz = vec2(40.0, 24.0);
            commit_region(doc, mid, CommitCrosshair::Keep, sz);
        } else if typing_allowed {
            let input = ctx.input(|i| i.clone());
            let ev = doc.math_editor.as_mut().unwrap().1.handle_input(&input);
            if input.key_pressed(Key::Tab) {
                ctx.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Tab);
                    i.consume_key(Modifiers::SHIFT, Key::Tab);
                });
            }
            match ev {
                EditorEvent::None => {}
                EditorEvent::Copy(text) => ctx.copy_text(text),
                EditorEvent::Cut(text) => {
                    ctx.copy_text(text);
                    let src = doc.math_editor.as_ref().unwrap().1.to_source();
                    if doc.sheet.get(mid).is_some_and(|r| r.text != src) {
                        doc.snapshot();
                        doc.sheet.get_mut(mid).unwrap().text = src;
                        doc.changed();
                    }
                }
                EditorEvent::Changed => {
                    let src = doc.math_editor.as_ref().unwrap().1.to_source();
                    if let Some(r) = doc.sheet.get_mut(mid) {
                        r.text = src;
                    }
                    doc.changed();
                }
                EditorEvent::Commit | EditorEvent::Cancel | EditorEvent::TabOut(_) => {
                    let sz = {
                        let ed = &doc.math_editor.as_ref().unwrap().1;
                        let r = doc.sheet.get(mid).unwrap();
                        let res = doc.calc.results.get(&mid);
                        let rdec = r.decimals.unwrap_or(doc.sheet.decimals);
                        measure_editor_layout(&ctx, pos2(r.x, r.y), ed, res, rdec, &pal, th).total_size
                    };
                    let cross = match ev {
                        EditorEvent::Commit => CommitCrosshair::Below,
                        EditorEvent::TabOut(fwd) => CommitCrosshair::Tab(fwd),
                        _ => CommitCrosshair::Keep,
                    };
                    commit_region(doc, mid, cross, sz);
                }
                EditorEvent::ConvertToText => {
                    let is_empty = doc.math_editor.as_ref().unwrap().1.is_empty();
                    doc.math_editor = None;
                    if let Some(r) = doc.sheet.get_mut(mid) {
                        r.kind = Kind::Text;
                        if is_empty {
                            r.text = " ".into();
                        } else {
                            r.text.push(' ');
                        }
                        let len = r.text.chars().count();
                        doc.last_edit = Some((mid, len));
                    }
                    doc.editing = Some(mid);
                    doc.focus_edit = true;
                    doc.changed();
                }
                EditorEvent::OpenMatrixDialog => {
                    *open_matrix = true;
                }
                EditorEvent::InsertPlot => {
                    let is_empty = doc.math_editor.as_ref().unwrap().1.is_empty();
                    if is_empty {
                        doc.math_editor = None;
                        doc.editing = None;
                        if let Some(r) = doc.sheet.get_mut(mid) {
                            r.kind = Kind::Plot;
                            r.text.clear();
                            r.plot = Some(model::PlotSpec::default());
                        }
                        doc.select_only(mid);
                        doc.changed();
                    } else {
                        commit_region(doc, mid, CommitCrosshair::Below, vec2(40.0, 24.0));
                        doc.insert(Kind::Plot, "");
                    }
                }
            }
        }
    }

    if doc.needs_calc {
        let path = vault.join(&doc.rel);
        doc.base_dir = path.parent().map(Path::to_path_buf);
        doc.recalc();
    }

    let defined: Vec<String> = doc.calc.vars.iter().map(|(n, _)| n.split('(').next().unwrap_or("").to_string()).collect();
    render::set_defined(defined.iter().cloned());
    editor::set_defined(defined);

    let measure_painter = ui.painter().clone();
    let ts = Typesetter { painter: &measure_painter, pal: &pal };
    let dec = doc.sheet.decimals;

    // Sizes of every region on the page.
    let mut sizes: Vec<(u64, egui::Vec2, Option<render::MB>, f32)> = vec![];
    for r in &doc.sheet.regions {
        let rdec = r.decimals.unwrap_or(dec);
        let (size, mb, asc) = if let Some((mid, ed)) = doc.math_editor.as_ref().filter(|(mid, _)| *mid == r.id) {
            let _ = mid;
            let res = doc.calc.results.get(&r.id);
            let l = measure_editor_layout(&ctx, pos2(r.x, r.y), ed, res, rdec, &pal, th);
            (vec2(l.total_size.x.max(28.0), l.total_size.y.max(22.0)), None, l.asc)
        } else {
            match r.kind {
                Kind::Math => {
                    let res = doc.calc.results.get(&r.id);
                    match res.and_then(|x| x.stmt.as_ref()) {
                        Some(stmt) => {
                            let mb = if let crate::math::Stmt::SymEval { expr, modifiers } = stmt {
                                render::symbolic_box(expr, modifiers, res.and_then(|x| x.sym_shown.as_ref()))
                            } else {
                                render::stmt_box(stmt, res.and_then(|x| x.shown.as_ref()), rdec)
                            };
                            let s = ts.measure(&mb, MATH_SIZE);
                            (vec2(s.w.max(20.0), s.asc + s.desc), Some(mb), s.asc)
                        }
                        None => {
                            let g = measure_painter.layout_no_wrap(r.text.clone(), FontId::monospace(15.0), th.text);
                            (vec2(g.size().x.max(20.0), g.size().y), None, 0.0)
                        }
                    }
                }
                Kind::Text => {
                    let g = measure_painter.layout_job(text_job(&r.text, r.width, th));
                    (vec2(g.size().x.max(40.0), g.size().y.max(18.0)), None, 0.0)
                }
                Kind::Plot => {
                    let p = r.plot.clone().unwrap_or_default();
                    (vec2(p.w, p.h), None, 0.0)
                }
                Kind::Image => {
                    let (w, h) = r.image.as_ref().map(|s| (s.w.max(24.0), s.h.max(24.0))).unwrap_or((120.0, 80.0));
                    (vec2(w, h), None, 0.0)
                }
            }
        };
        sizes.push((r.id, size, mb, asc));
    }
    doc.region_sizes.clear();
    for (id, sz, _, _) in &sizes {
        doc.region_sizes.insert(*id, *sz);
    }
    let mut page = vec2(900.0, 1100.0);
    for (i, r) in doc.sheet.regions.iter().enumerate() {
        page.x = page.x.max(r.x + sizes[i].1.x + 200.0);
        page.y = page.y.max(r.y + sizes[i].1.y + 500.0);
    }

    let mut acts: Vec<Act> = vec![];
    let mut canvas_id = Id::NULL;
    let mut sa = egui::ScrollArea::both().auto_shrink([false, false]).id_salt(("sheet", doc.rel.clone()));
    if let Some(y) = doc.scroll_to.take() {
        sa = sa.vertical_scroll_offset(y);
    }
    sa.show(ui, |ui| {
        let (rect, canvas) = ui.allocate_exact_size(page, Sense::click_and_drag());
        canvas_id = canvas.id;
        let origin = rect.min + vec2(0.0, 0.0);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, th.page);
        // Faint dot grid in the visible part.
        let vis = ui.clip_rect().intersect(rect);
        let step = 24.0;
        let mut gy = ((vis.min.y - origin.y) / step).floor() * step;
        while origin.y + gy < vis.max.y {
            let mut gx = ((vis.min.x - origin.x) / step).floor() * step;
            while origin.x + gx < vis.max.x {
                painter.circle_filled(pos2(origin.x + gx, origin.y + gy), 1.0, th.dots);
                gx += step;
            }
            gy += step;
        }

        if canvas.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = canvas.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.interact_pos())) {
                let shift = ui.input(|i| i.modifiers.shift);
                acts.push(Act::MarqueeStart((p - origin).to_pos2(), shift));
            }
        }
        if canvas.dragged_by(egui::PointerButton::Primary) && doc.marquee.is_some() {
            if let Some(p) = canvas.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos())) {
                acts.push(Act::MarqueeUpdate((p - origin).to_pos2()));
            }
        }
        if doc.marquee.is_some()
            && (canvas.drag_stopped_by(egui::PointerButton::Primary) || !ui.input(|i| i.pointer.primary_down()))
        {
            acts.push(Act::MarqueeEnd);
        }
        if canvas.clicked() {
            if let Some(p) = canvas.interact_pointer_pos() {
                let p = p - origin;
                acts.push(Act::Crosshair(pos2((p.x / 4.0).round() * 4.0, (p.y / 4.0).round() * 4.0)));
            }
        }

        let ts = Typesetter { painter: &painter, pal: &pal };
        let active_math_id = doc.math_editor.as_ref().map(|(mid, _)| *mid);
        let multi_count = doc.multi_selected.len();
        for (i, r) in doc.sheet.regions.iter().enumerate() {
            let (_, size, mb, asc) = &sizes[i];
            let pos = origin + vec2(r.x, r.y);
            let rr = Rect::from_min_size(pos, *size);
            let id = Id::unique(("region", doc.rel.clone(), r.id));
            let selected = doc.is_selected(r.id);
            let single_selected = selected && multi_count <= 1;
            let editing = doc.editing == Some(r.id);
            if !editing && !selected && !rr.expand(40.0).intersects(vis.expand(120.0)) {
                continue;
            }
            let res = doc.calc.results.get(&r.id);
            let rdec = r.decimals.unwrap_or(dec);

            if editing && r.kind == Kind::Math && active_math_id == Some(r.id) {
                let ed = &mut doc.math_editor.as_mut().unwrap().1;
                let ed_id = Id::unique(("math_ed", doc.rel.clone(), r.id));
                let layout = editor::layout_and_paint(
                    &painter,
                    pos,
                    ed,
                    res.and_then(|x| x.shown.as_ref()),
                    res.and_then(|x| x.sym_shown.as_ref()),
                    res.and_then(|x| x.error.as_deref()),
                    rdec,
                    MATH_SIZE,
                    &pal,
                    th,
                    true,
                );
                let ed_rect = Rect::from_min_size(pos, vec2(layout.total_size.x.max(28.0), layout.total_size.y.max(22.0)));
                painter.rect_stroke(ed_rect.expand(5.0), 6.0, Stroke::new(1.5, th.accent), egui::StrokeKind::Outside);
                let resp = ui.interact(ed_rect.expand(5.0), ed_id, Sense::click_and_drag());
                if ui.is_enabled() && (doc.focus_edit || (typing_allowed && ctx.memory(|m| m.focused().is_none()))) {
                    resp.request_focus();
                }
                if resp.has_focus() {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            ed_id,
                            EventFilter {
                                tab: true,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: true,
                            },
                        );
                    });
                }
                if resp.clicked() {
                    resp.request_focus();
                    if let Some(p) = resp.interact_pointer_pos() {
                        ed.click_at(&layout, p);
                    }
                }
                // Dragging inside the formula body selects; dragging the frame margin moves the region.
                let origin = ctx.input(|i| i.pointer.press_origin());
                let in_body = origin.is_some_and(|o| ed_rect.contains(o));
                if in_body {
                    if resp.dragged() {
                        resp.request_focus();
                        if let (Some(o), Some(p)) = (origin, resp.interact_pointer_pos()) {
                            ed.drag_select(&layout, o, p);
                        }
                    }
                } else {
                    if resp.drag_started() {
                        acts.push(Act::DragStart);
                    }
                    if resp.dragged() {
                        acts.push(Act::Move(r.id, resp.drag_delta()));
                    }
                    if resp.drag_stopped() {
                        acts.push(Act::DragEnd);
                    }
                }
                continue;
            }

            if editing && r.kind == Kind::Text {
                let edit_id = Id::unique(("edit", doc.rel.clone(), r.id));
                let mut text = r.text.clone();
                let mut focus = doc.focus_edit;
                if doc.focus_edit {
                    let mut st = egui::text_edit::TextEditState::load(&ctx, edit_id).unwrap_or_default();
                    let at = match doc.last_edit {
                        Some((lid, c)) if lid == r.id => c.min(text.chars().count()),
                        _ => text.chars().count(),
                    };
                    st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
                    st.store(&ctx, edit_id);
                }
                if let Some(ins) = pending_insert.take() {
                    let mut st = egui::text_edit::TextEditState::load(&ctx, edit_id).unwrap_or_default();
                    let at = st.cursor.char_range().map(|c| c.primary.index.0).or(doc.last_edit.filter(|l| l.0 == r.id).map(|l| l.1));
                    let at = at.unwrap_or(text.chars().count()).min(text.chars().count());
                    let new_at = insert_at(&mut text, at, &ins);
                    st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_at))));
                    st.store(&ctx, edit_id);
                    focus = true;
                    acts.push(Act::SetText(r.id, text.clone()));
                }
                let tw = match r.width {
                    Some(w) => w.max(120.0),
                    None => {
                        let max_line_w = text
                            .split('\n')
                            .map(|line| painter.layout_no_wrap(line.to_string(), FontId::proportional(15.0), th.text).size().x)
                            .fold(0.0f32, f32::max);
                        (max_line_w + 36.0).max(180.0)
                    }
                };
                let rows = text.split('\n').count().max(1);
                let w = tw + 16.0;
                let box_rect = Rect::from_min_size(pos - vec2(7.0, 5.0), vec2(w + 14.0, 30.0 + 20.0 * (rows as f32 - 1.0)));
                let cut = ui.input(|i| i.events.contains(&egui::Event::Cut));
                let out = ui
                    .scope_builder(UiBuilder::new().max_rect(box_rect), |ui| {
                        TextEdit::multiline(&mut text)
                            .font(FontId::proportional(15.0))
                            .desired_rows(rows)
                            .hint_text("text…  (# heading, - bullet)")
                            .id(edit_id)
                            .desired_width(w)
                            .margin(vec2(6.0, 4.0))
                            .background_color(th.side)
                            .show(ui)
                    })
                    .inner;
                let frame_rect = out.response.rect.expand(1.0);
                painter.rect_stroke(frame_rect, 5.0, Stroke::new(1.5, th.accent), egui::StrokeKind::Outside);
                let handle_busy = paint_text_resize_handles(
                    ui,
                    &painter,
                    frame_rect,
                    r.id,
                    r.x,
                    r.width,
                    tw,
                    th,
                    &mut acts,
                );
                if focus && ui.is_enabled() {
                    out.response.request_focus();
                }
                if let Some(c) = out.cursor_range {
                    acts.push(Act::Cursor(r.id, c.primary.index.0));
                }
                if out.response.changed() {
                    if cut {
                        acts.push(Act::Snapshot);
                    }
                    acts.push(Act::SetText(r.id, text.clone()));
                }
                let enter = ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command);
                let esc = ui.input(|i| i.key_pressed(Key::Escape));
                if ui.is_enabled() {
                    if enter || esc {
                        acts.push(Act::Commit(r.id, CommitCrosshair::Below));
                    } else if out.response.lost_focus() && !focus && !handle_busy {
                        acts.push(Act::Commit(r.id, CommitCrosshair::Keep));
                    }
                }
                continue;
            }

            // Not editing: paint the region and make it clickable and draggable.
            let resp = ui.interact(rr.expand(4.0), id, Sense::click_and_drag());
            if selected {
                painter.rect(rr.expand(5.0), CornerRadius::same(6), th.accent_soft, Stroke::new(1.0, th.accent), egui::StrokeKind::Outside);
            } else if resp.hovered() {
                painter.rect_stroke(rr.expand(5.0), 6.0, Stroke::new(1.0, th.border), egui::StrokeKind::Outside);
            } else if r.kind == Kind::Math && r.disable_calc == Some(true) {
                painter.rect_stroke(rr.expand(3.0), 4.0, Stroke::new(1.0, th.border.gamma_multiply(0.75)), egui::StrokeKind::Outside);
            }
            match r.kind {
                Kind::Math => {
                    if let Some(mb) = mb {
                        ts.paint(mb, pos.x, pos.y + asc, MATH_SIZE);
                    } else {
                        let col = if r.disable_calc == Some(true) { th.muted } else { th.error };
                        painter.text(pos, Align2::LEFT_TOP, &r.text, FontId::monospace(15.0), col);
                    }
                    if let Some(e) = res.and_then(|x| x.error.as_ref()) {
                        let y = rr.max.y + 3.0;
                        painter.line_segment([pos2(rr.min.x, y), pos2(rr.max.x, y)], Stroke::new(1.5, th.error));
                        painter.text(pos2(rr.min.x, y + 3.0), Align2::LEFT_TOP, e, FontId::proportional(11.5), th.error);
                    }
                }
                Kind::Text => {
                    let g = painter.layout_job(text_job(&r.text, r.width, th));
                    painter.galley(pos, g, th.text);
                }
                Kind::Plot => {
                    let spec = r.plot.clone().unwrap_or_default();
                    let d_opt = res.and_then(|x| x.plot.as_ref());
                    let kind = spec.effective_kind();
                    if kind.orbits() {
                        if let Some(d) = d_opt.filter(|d| d.surface.is_some()) {
                            plot::paint_3d(&painter, rr, d, kind, spec.yaw, spec.pitch, th);
                        } else if let Some(b64) = spec.preview_png_b64.as_deref() {
                            if let Some(tex) = decode_png_texture(&ctx, &mut doc.textures, &mut doc.failed_textures, r.id, b64) {
                                painter.image(tex.id(), rr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                painter.rect_stroke(rr, 4.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
                            } else if let Some(d) = d_opt {
                                plot::paint_3d(&painter, rr, d, kind, spec.yaw, spec.pitch, th);
                            }
                        } else if let Some(d) = d_opt {
                            plot::paint_3d(&painter, rr, d, kind, spec.yaw, spec.pitch, th);
                        }
                    } else if kind != PlotKind::Xy {
                        if let Some(data) = d_opt {
                            match kind {
                                PlotKind::Polar => plot::paint_polar(&painter, rr, data, th),
                                PlotKind::Contour => plot::paint_contour(&painter, rr, data, th),
                                PlotKind::VectorField => plot::paint_vector_field(&painter, rr, data, th),
                                _ => unreachable!(),
                            }
                        }
                    } else {
                        let has_series = d_opt.is_some_and(|d| !d.series.is_empty());
                        if has_series {
                            if let Some(d) = d_opt {
                                plot::paint(&painter, rr, d, &spec.x, th);
                            }
                        } else if let Some(b64) = spec.preview_png_b64.as_deref() {
                            if let Some(tex) = decode_png_texture(&ctx, &mut doc.textures, &mut doc.failed_textures, r.id, b64) {
                                painter.image(tex.id(), rr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                painter.rect_stroke(rr, 4.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
                            } else if let Some(d) = d_opt {
                                plot::paint(&painter, rr, d, &spec.x, th);
                            }
                        } else if let Some(d) = d_opt {
                            plot::paint(&painter, rr, d, &spec.x, th);
                        }
                    }
                }
                Kind::Image => {
                    if let Some(spec) = r.image.as_ref() {
                        if let Some(tex) = decode_png_texture(&ctx, &mut doc.textures, &mut doc.failed_textures, r.id, &spec.png_b64) {
                            painter.image(tex.id(), rr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        } else {
                            painter.rect(rr, 4.0, th.plot_bg, Stroke::new(1.0, th.error), egui::StrokeKind::Inside);
                            painter.text(rr.center(), Align2::CENTER_CENTER, "Invalid image", FontId::proportional(12.5), th.error);
                        }
                    } else {
                        painter.rect(rr, 4.0, th.plot_bg, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
                    }
                }
            }
            let is_3d_orbit_drag = r.kind == Kind::Plot
                && single_selected
                && r.plot.as_ref().is_some_and(|p| p.effective_kind().orbits())
                && resp.interact_pointer_pos().is_some_and(|p| p.y > rr.min.y + 18.0);
            if resp.drag_started() {
                acts.push(Act::DragStart);
                if !selected {
                    acts.push(Act::Select(r.id));
                }
            }
            if resp.dragged() {
                if is_3d_orbit_drag {
                    if let Some(spec) = &r.plot {
                        let d = resp.drag_delta();
                        let yaw = spec.yaw + d.x * 0.012;
                        let pitch = (spec.pitch + d.y * 0.012).clamp(-1.4, 1.4);
                        acts.push(Act::SetPlotView(r.id, yaw, pitch));
                    }
                } else {
                    acts.push(Act::Move(r.id, resp.drag_delta()));
                }
            }
            if resp.drag_stopped() {
                acts.push(Act::DragEnd);
            }
            if resp.clicked() {
                if ui.input(|i| i.modifiers.shift) {
                    acts.push(Act::ToggleSelect(r.id));
                } else if matches!(r.kind, Kind::Plot | Kind::Image) {
                    acts.push(Act::Select(r.id));
                } else {
                    acts.push(Act::Edit(r.id, pos, resp.interact_pointer_pos()));
                }
            }
            let rid = r.id;
            let kind = r.kind;
            let has_fixed_width = r.kind == Kind::Text && r.width.is_some();
            let group_menu = selected && multi_count > 1;
            resp.context_menu(|ui| {
                use crate::app::Cmd;
                for (label, cmd) in [
                    ("Cut (Ctrl+X)", Cmd::CutSelected),
                    ("Copy (Ctrl+C)", Cmd::CopySelected),
                    ("Copy as Mathcad XML", Cmd::CopyAsMathcad),
                    ("Copy as SMath XML", Cmd::CopyAsSmath),
                    ("Paste (Ctrl+V)", Cmd::PasteClipboard),
                    ("Export selected regions as .xmcd…", Cmd::ExportSelectionMathcad),
                    ("Export selected regions as .sm…", Cmd::ExportSelectionSmath),
                ] {
                    if ui.button(label).clicked() {
                        acts.push(Act::Clipboard(rid, cmd));
                        ui.close();
                    }
                }
                ui.separator();
                if !group_menu && !matches!(kind, Kind::Plot | Kind::Image) && ui.button("✏  Edit").clicked() {
                    acts.push(Act::Edit(rid, pos, None));
                    ui.close();
                }
                if !group_menu && has_fixed_width && ui.button("↔  Auto-fit width").clicked() {
                    acts.push(Act::SetWidth(rid, None));
                    ui.close();
                }
                if group_menu {
                    if ui.button(format!("⧉  Duplicate ({multi_count})")).clicked() {
                        acts.push(Act::DuplicateSelected);
                        ui.close();
                    }
                    if ui.button(format!("🗑  Delete ({multi_count})")).clicked() {
                        acts.push(Act::DeleteSelected);
                        ui.close();
                    }
                } else {
                    if ui.button("⧉  Duplicate").clicked() {
                        acts.push(Act::Duplicate(rid));
                        ui.close();
                    }
                    if ui.button("🗑  Delete").clicked() {
                        acts.push(Act::Delete(rid));
                        ui.close();
                    }
                }
            });

            if r.kind == Kind::Text && single_selected {
                paint_text_resize_handles(
                    ui,
                    &painter,
                    rr.expand(5.0),
                    r.id,
                    r.x,
                    r.width,
                    rr.width(),
                    th,
                    &mut acts,
                );
            }

            if r.kind == Kind::Image && single_selected {
                if let Some(mut spec) = r.image.clone() {
                    let before_w = spec.w;
                    let before_h = spec.h;
                    let h = Rect::from_center_size(rr.max, vec2(14.0, 14.0));
                    let hr = ui.interact(h, id.with("img_resize"), Sense::drag());
                    painter.circle_filled(rr.max, 5.0, th.accent);
                    if hr.drag_started() {
                        acts.push(Act::DragStart);
                    }
                    if hr.dragged() {
                        spec.w = (spec.w.max(24.0) + hr.drag_delta().x).max(24.0);
                        spec.h = (spec.h.max(24.0) + hr.drag_delta().y).max(24.0);
                    }
                    if hr.drag_stopped() {
                        acts.push(Act::DragEnd);
                    }
                    if (spec.w - before_w).abs() > f32::EPSILON || (spec.h - before_h).abs() > f32::EPSILON {
                        acts.push(Act::SetImage(r.id, spec));
                    }
                }
            }

            // Graph settings under a selected graph.
            if r.kind == Kind::Plot && single_selected {
                let mut spec = r.plot.clone().unwrap_or_default();
                let before = format!("{:?}", spec);
                let panel_h = 114.0;
                let frame_rect = Rect::from_min_size(pos2(rr.min.x, rr.max.y + 10.0), vec2(rr.width().max(380.0), panel_h));
                ui.scope_builder(UiBuilder::new().max_rect(frame_rect), |ui| {
                    egui::Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(6).inner_margin(6).show(ui, |ui| {
                        let kinds = [
                            (PlotKind::Xy, "X-Y"), (PlotKind::Polar, "Polar"),
                            (PlotKind::Contour, "Contour"), (PlotKind::Surface3d, "3D Surf"),
                            (PlotKind::Scatter3d, "3D Scatter"), (PlotKind::Bar3d, "3D Bar"),
                            (PlotKind::VectorField, "VecField"),
                        ];
                        let previous = spec.effective_kind();
                        let mut kind = previous;
                        let label = kinds.iter().find(|(k, _)| *k == kind).unwrap().1;
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt((r.id, "plot_type"))
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    for (choice, label) in kinds {
                                        ui.selectable_value(&mut kind, choice, label);
                                    }
                                });
                            if kind.orbits() && ui.button("Reset view").clicked() {
                                spec.yaw = 0.65;
                                spec.pitch = 0.55;
                            }
                        });
                        if kind != previous {
                            spec.switch_kind(kind);
                        }
                        let two_axes = kind.orbits() || matches!(kind, PlotKind::Contour | PlotKind::VectorField);
                        if two_axes {
                            ui.horizontal(|ui| {
                                let (label, hint) = if kind == PlotKind::VectorField {
                                    ("u; v", "u(x,y); v(x,y)")
                                } else {
                                    ("z / M", "z(x,y), function, or matrix")
                                };
                                ui.label(egui::RichText::new(label).color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.ys).desired_width(rr.width().max(380.0) - 70.0).hint_text(hint));
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("x").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.x).desired_width(48.0));
                                ui.label(egui::RichText::new("from").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.xmin).desired_width(55.0));
                                ui.label(egui::RichText::new("to").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.xmax).desired_width(55.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("y").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.y).desired_width(48.0));
                                ui.label(egui::RichText::new("from").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.ymin).desired_width(55.0));
                                ui.label(egui::RichText::new("to").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.ymax).desired_width(55.0));
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(if kind == PlotKind::Polar { "r" } else { "y" }).color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.ys).desired_width(rr.width().max(380.0) - 40.0).hint_text("curves, separated by ;"));
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(if kind == PlotKind::Polar { "θ" } else { "x" }).color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.x).desired_width(70.0));
                                ui.label(egui::RichText::new("from").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.xmin).desired_width(70.0));
                                ui.label(egui::RichText::new("to").color(th.muted));
                                ui.add(TextEdit::singleline(&mut spec.xmax).desired_width(70.0));
                            });
                        }
                    });
                });
                // Resize handle in the corner.
                let h = Rect::from_center_size(rr.max, vec2(14.0, 14.0));
                let hr = ui.interact(h, id.with("resize"), Sense::drag());
                painter.circle_filled(rr.max, 5.0, th.accent);
                if hr.dragged() {
                    spec.w = (spec.w + hr.drag_delta().x).max(160.0);
                    spec.h = (spec.h + hr.drag_delta().y).max(110.0);
                }
                if format!("{:?}", spec) != before {
                    acts.push(Act::SetPlot(r.id, spec));
                }
            }
        }

        // Marquee selection rectangle.
        if let Some((p0, p1)) = doc.marquee {
            let sel_rect = Rect::from_two_pos(origin + p0.to_vec2(), origin + p1.to_vec2());
            painter.rect(
                sel_rect,
                CornerRadius::same(2),
                th.accent.gamma_multiply(0.16),
                Stroke::new(1.5, th.accent),
                egui::StrokeKind::Outside,
            );
        }

        // The red cross where new math goes.
        if doc.editing.is_none() && !doc.has_selection() && doc.marquee.is_none() {
            let c = origin + doc.crosshair.to_vec2();
            let st = Stroke::new(1.5, th.error);
            painter.line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], st);
            painter.line_segment([c - vec2(0.0, 7.0), c + vec2(0.0, 7.0)], st);
        }
    });

    // Clear focus_edit after the rendered editors had a chance to consume it;
    // typing-on-crosshair or `acts` below may set it to true for the next frame.
    doc.focus_edit = false;

    // Typing on the page starts a new region at the cross (Mathcad 15 zero-click entry).
    let no_widget_focus = ctx.memory(|m| m.focused().is_none() || m.focused() == Some(canvas_id));
    if typing_allowed && doc.editing.is_none() && doc.math_editor.is_none() && no_widget_focus && acts.is_empty() {
        let ctrl_m = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command) && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::M));
        let ctrl_a = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command) && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::A));
        if ctrl_m {
            *open_matrix = true;
        } else if ctrl_a {
            acts.push(Act::SelectAll);
        } else {
            let typed: String = ui.input(|i| {
                let ctrl_no_alt = (i.modifiers.ctrl || i.modifiers.command) && !i.modifiers.alt;
                if ctrl_no_alt || i.modifiers.mac_cmd {
                    return String::new();
                }
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Text(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect()
            });
            if !typed.is_empty() {
                if let Some(rest) = typed.strip_prefix('"') {
                    doc.insert(Kind::Text, rest);
                } else if typed.starts_with('@') {
                    doc.insert(Kind::Plot, "");
                } else if typed != " " {
                    let id = doc.insert(Kind::Math, "");
                    let input = ui.input(|i| i.clone());
                    if let Some((_, ed)) = &mut doc.math_editor {
                        let ev = ed.handle_input(&input);
                        if ev == EditorEvent::Changed {
                            let src = ed.to_source();
                            if let Some(r) = doc.sheet.get_mut(id) {
                                r.text = src;
                            }
                            doc.changed();
                        }
                    }
                    ctx.request_repaint();
                }
            } else {
                // Check Mathcad 15 Ctrl+<key> hotkeys (e.g. Ctrl+\, Ctrl+I, Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+4, ...).
                let mut matched_probe = None;
                ui.input(|i| {
                    for ev in &i.events {
                        if let egui::Event::Key { key, pressed: true, modifiers, .. } = ev {
                            if (modifiers.ctrl || modifiers.command) && !modifiers.alt {
                                let mut probe = EditState::new();
                                let res = probe.handle_key(*key, *modifiers);
                                if res != EditorEvent::None && res != EditorEvent::OpenMatrixDialog {
                                    matched_probe = Some(probe);
                                    break;
                                }
                            }
                        }
                    }
                });
                if let Some(probe) = matched_probe {
                    let id = doc.insert(Kind::Math, "");
                    let src = probe.to_source();
                    if let Some(r) = doc.sheet.get_mut(id) {
                        r.text = src;
                    }
                    doc.math_editor = Some((id, probe));
                    doc.changed();
                    ctx.request_repaint();
                } else if doc.has_selection() {
                    if ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
                        acts.push(Act::DeleteSelected);
                    } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                        acts.push(Act::ClearSelection);
                    }
                }
            }
        }
    }

    let mut clipboard_command = None;
    for a in acts {
        match a {
            Act::Clipboard(id, cmd) => {
                if let Some(active) = doc.editing {
                    commit_region(doc, active, CommitCrosshair::Keep, vec2(40.0, 24.0));
                }
                if cmd != crate::app::Cmd::PasteClipboard && !doc.is_selected(id) {
                    doc.select_only(id);
                }
                clipboard_command = Some(cmd);
            }
            Act::Select(id) => {
                if let Some(prev_ed) = doc.editing {
                    if prev_ed != id {
                        let sz = sizes.iter().find(|s| s.0 == prev_ed).map(|s| s.1).unwrap_or(vec2(24.0, 24.0));
                        commit_region(doc, prev_ed, CommitCrosshair::Keep, sz);
                    }
                }
                doc.select_only(id);
            }
            Act::ToggleSelect(id) => {
                if let Some(prev_ed) = doc.editing {
                    if prev_ed != id {
                        let sz = sizes.iter().find(|s| s.0 == prev_ed).map(|s| s.1).unwrap_or(vec2(24.0, 24.0));
                        commit_region(doc, prev_ed, CommitCrosshair::Keep, sz);
                    }
                }
                doc.toggle_select(id);
            }
            Act::SelectAll => doc.select_all(),
            Act::ClearSelection => doc.clear_selection(),
            Act::MarqueeStart(p, shift) => {
                if let Some(prev_ed) = doc.editing {
                    let sz = sizes.iter().find(|s| s.0 == prev_ed).map(|s| s.1).unwrap_or(vec2(24.0, 24.0));
                    commit_region(doc, prev_ed, CommitCrosshair::Keep, sz);
                }
                if shift {
                    if doc.multi_selected.is_empty() {
                        if let Some(sel) = doc.selected {
                            doc.multi_selected.insert(sel);
                        }
                    }
                    doc.marquee_base = doc.multi_selected.clone();
                } else {
                    doc.marquee_base.clear();
                    doc.multi_selected.clear();
                    doc.selected = None;
                }
                doc.marquee = Some((p, p));
                let r = Rect::from_two_pos(p, p);
                let base = doc.marquee_base.clone();
                doc.select_in_rect(r, &base);
            }
            Act::MarqueeUpdate(p) => {
                if let Some((p0, _)) = doc.marquee {
                    doc.marquee = Some((p0, p));
                    let r = Rect::from_two_pos(p0, p);
                    let base = doc.marquee_base.clone();
                    doc.select_in_rect(r, &base);
                }
            }
            Act::MarqueeEnd => {
                doc.marquee = None;
                doc.marquee_base.clear();
            }
            Act::Cursor(id, idx) => doc.last_edit = Some((id, idx)),
            Act::Edit(id, region_pos, click_pos) => {
                if let Some(prev_ed) = doc.editing {
                    if prev_ed != id {
                        let sz = sizes.iter().find(|s| s.0 == prev_ed).map(|s| s.1).unwrap_or(vec2(24.0, 24.0));
                        commit_region(doc, prev_ed, CommitCrosshair::Keep, sz);
                    }
                }
                doc.snapshot();
                doc.select_only(id);
                doc.editing = Some(id);
                doc.focus_edit = true;
                doc.last_edit = None;
                if let Some(r) = doc.sheet.get(id).cloned() {
                    if r.kind == Kind::Math {
                        let mut ed = EditState::from_source(&r.text);
                        if let Some(cp) = click_pos {
                            let res = doc.calc.results.get(&id);
                            let rdec = r.decimals.unwrap_or(doc.sheet.decimals);
                            let layout = measure_editor_layout(&ctx, region_pos, &ed, res, rdec, &pal, th);
                            ed.click_at(&layout, cp);
                        }
                        doc.math_editor = Some((id, ed));
                    } else {
                        doc.math_editor = None;
                    }
                }
            }
            Act::DragStart => doc.snapshot(),
            Act::Snapshot => doc.snapshot(),
            Act::Move(id, d) => {
                if doc.is_selected(id) && doc.multi_selected.len() > 1 {
                    let ids: HashSet<u64> = doc.selected_ids().into_iter().collect();
                    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
                    for r in &doc.sheet.regions {
                        if ids.contains(&r.id) {
                            min_x = min_x.min(r.x);
                            min_y = min_y.min(r.y);
                        }
                    }
                    let dx = if min_x.is_finite() { d.x.max(-min_x) } else { d.x };
                    let dy = if min_y.is_finite() { d.y.max(-min_y) } else { d.y };
                    for r in &mut doc.sheet.regions {
                        if ids.contains(&r.id) {
                            r.x = (r.x + dx).max(0.0);
                            r.y = (r.y + dy).max(0.0);
                        }
                    }
                } else if let Some(r) = doc.sheet.get_mut(id) {
                    r.x = (r.x + d.x).max(0.0);
                    r.y = (r.y + d.y).max(0.0);
                }
            }
            Act::DragEnd => doc.changed(),
            Act::Commit(id, cross) => {
                let sz = sizes.iter().find(|s| s.0 == id).map(|s| s.1).unwrap_or(vec2(24.0, 24.0));
                commit_region(doc, id, cross, sz);
            }
            Act::Delete(id) => doc.delete(id),
            Act::DeleteSelected => doc.delete_selected(),
            Act::Duplicate(id) => {
                if let Some(r) = doc.sheet.get(id).cloned() {
                    doc.snapshot();
                    let nid = doc.sheet.next_id();
                    doc.sheet.regions.push(Region { id: nid, x: r.x + 24.0, y: r.y + 24.0, ..r });
                    doc.select_only(nid);
                    doc.changed();
                }
            }
            Act::DuplicateSelected => doc.duplicate_selected(),
            Act::SetText(id, t) => {
                if let Some(r) = doc.sheet.get_mut(id) && r.text != t {
                    r.text = t;
                    doc.changed();
                }
            }
            Act::SetWidth(id, w) => {
                if let Some(r) = doc.sheet.get_mut(id) {
                    r.width = w;
                    doc.needs_save = true;
                }
            }
            Act::SetPosAndWidth(id, x, w) => {
                if let Some(r) = doc.sheet.get_mut(id) {
                    r.x = x.max(0.0);
                    r.width = w;
                    doc.needs_save = true;
                }
            }
            Act::SetPlot(id, p) => {
                if let Some(r) = doc.sheet.get_mut(id) {
                    r.plot = Some(p);
                    doc.changed();
                }
            }
            Act::SetPlotView(id, yaw, pitch) => {
                if let Some(r) = doc.sheet.get_mut(id) {
                    if let Some(p) = &mut r.plot {
                        p.yaw = yaw;
                        p.pitch = pitch;
                        doc.needs_save = true;
                    }
                }
            }
            Act::SetImage(id, img) => {
                if let Some(r) = doc.sheet.get_mut(id) {
                    r.image = Some(img);
                    doc.changed();
                }
            }
            Act::Crosshair(p) => {
                if let Some(prev_ed) = doc.editing {
                    let sz = sizes.iter().find(|s| s.0 == prev_ed).map(|s| s.1).unwrap_or(vec2(24.0, 24.0));
                    commit_region(doc, prev_ed, CommitCrosshair::Keep, sz);
                }
                doc.crosshair = p;
                doc.clear_selection();
            }
        }
    }
    clipboard_command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_is_undoable_and_paste_preserves_region_offsets_and_settings() {
        let mut doc = Doc::new("test.calc".into(), Sheet::default());
        let a = doc.sheet.add(Kind::Plot, 65.0, 105.0, "");
        let b = doc.sheet.add(Kind::Math, 25.0, 30.0, "x := 3");
        doc.sheet.get_mut(b).unwrap().decimals = Some(6);
        doc.select_all();
        let cut = doc.cut_selected();
        assert_eq!(cut.iter().map(|r| r.id).collect::<Vec<_>>(), [b, a]);
        assert!(doc.sheet.regions.is_empty() && doc.needs_save);
        doc.undo();
        assert_eq!(doc.sheet.order(), [b, a]);
        doc.crosshair = pos2(100.0, 250.0);
        doc.paste_regions(cut);
        let ids = doc.selected_ids();
        assert_eq!(ids.len(), 2);
        let b = doc.sheet.get(ids[0]).unwrap();
        let a = doc.sheet.get(ids[1]).unwrap();
        assert_eq!((b.x, b.y, b.decimals), (100.0, 250.0, Some(6)));
        assert_eq!((a.x, a.y, a.kind), (140.0, 325.0, Kind::Plot));
        assert!(a.plot.is_some());
        doc.undo();
        assert_eq!(doc.sheet.regions.len(), 2);
    }

    #[test]
    fn parses_rich_text_spans_and_image_bounds() {
        let mut spans = Vec::new();
        parse_rich_spans("Check *E* and **force** and ***both***", false, false, &mut spans);
        assert_eq!(
            spans,
            vec![
                ("Check ".into(), false, false),
                ("E".into(), false, true),
                (" and ".into(), false, false),
                ("force".into(), true, false),
                (" and ".into(), false, false),
                ("both".into(), true, true),
            ]
        );

        let mut math_like = Vec::new();
        parse_rich_spans("2 * 3 * 4", false, false, &mut math_like);
        assert_eq!(math_like, vec![("2 * 3 * 4".into(), false, false)]);

        let th = Theme::dark();
        let job = text_job("# **Section**\n- *item* one", Some(320.0), &th);
        assert_eq!(job.wrap.max_width, 320.0);
        assert_eq!(job.text, "Section\n•  item one");

        let dyn_job = text_job("Dynamic single line text", None, &th);
        assert!(dyn_job.wrap.max_width.is_infinite());

        let mut sheet = Sheet::default();
        sheet.add_image(10.0, 50.0, model::ImageSpec { png_b64: String::new(), w: 200.0, h: 180.0 });
        let doc = Doc::new(PathBuf::from("test.cn"), sheet);
        assert!(doc.crosshair.y >= 260.0);
        assert!(doc.textures.is_empty());
    }

    #[test]
    fn separate_regions_resolves_overlaps_and_undoes() {
        let mut sheet = Sheet::default();
        let a = sheet.add(Kind::Text, 40.0, 20.0, "Heading");
        let b = sheet.add(Kind::Math, 40.0, 32.0, "x := 5");
        let c = sheet.add(Kind::Math, 400.0, 24.0, "y := 10"); // side-by-side, should NOT be pushed
        let mut doc = Doc::new(PathBuf::from("sep.cn"), sheet);
        doc.region_sizes.insert(a, vec2(200.0, 30.0));
        doc.region_sizes.insert(b, vec2(120.0, 24.0));
        doc.region_sizes.insert(c, vec2(120.0, 24.0));

        let moved = doc.separate_regions();
        assert_eq!(moved, 1);
        assert_eq!(doc.sheet.get(a).unwrap().y, 20.0);
        assert!(doc.sheet.get(b).unwrap().y >= 60.0);
        assert_eq!(doc.sheet.get(c).unwrap().y, 24.0);

        doc.undo();
        assert_eq!(doc.sheet.get(b).unwrap().y, 32.0);
    }

    #[test]
    fn marquee_select_and_group_delete_undo() {
        let mut sheet = Sheet::default();
        let a = sheet.add(Kind::Math, 40.0, 20.0, "a := 1");
        let b = sheet.add(Kind::Math, 40.0, 70.0, "b := 2");
        let c = sheet.add(Kind::Math, 400.0, 300.0, "c := 3");
        let mut doc = Doc::new(PathBuf::from("marquee.cn"), sheet);
        doc.region_sizes.insert(a, vec2(80.0, 24.0));
        doc.region_sizes.insert(b, vec2(80.0, 24.0));
        doc.region_sizes.insert(c, vec2(80.0, 24.0));

        let empty_base = HashSet::new();
        doc.select_in_rect(Rect::from_two_pos(pos2(30.0, 15.0), pos2(140.0, 100.0)), &empty_base);
        assert!(doc.is_selected(a));
        assert!(doc.is_selected(b));
        assert!(!doc.is_selected(c));
        assert_eq!(doc.selected_ids(), vec![a, b]);

        // Shift-marquee union preserves `a` and adds `c`.
        let mut base = HashSet::new();
        base.insert(a);
        doc.select_in_rect(Rect::from_two_pos(pos2(390.0, 290.0), pos2(490.0, 330.0)), &base);
        assert_eq!(doc.selected_ids(), vec![a, c]);

        doc.delete_selected();
        assert_eq!(doc.sheet.regions.len(), 1);
        assert!(doc.sheet.get(b).is_some());
        assert!(!doc.has_selection());

        doc.undo();
        assert_eq!(doc.sheet.regions.len(), 3);
    }

    #[test]
    fn duplicate_selected_offsets_group() {
        let mut sheet = Sheet::default();
        let a = sheet.add(Kind::Math, 40.0, 20.0, "x := 1");
        let b = sheet.add(Kind::Text, 40.0, 60.0, "note");
        let mut doc = Doc::new(PathBuf::from("dup.cn"), sheet);
        doc.select_only(a);
        doc.toggle_select(b);
        assert_eq!(doc.selected_ids(), vec![a, b]);

        doc.duplicate_selected();
        assert_eq!(doc.sheet.regions.len(), 4);
        let sel = doc.selected_ids();
        assert_eq!(sel.len(), 2);
        assert!(!sel.contains(&a) && !sel.contains(&b));
        assert_eq!(doc.sheet.get(sel[0]).unwrap().x, 64.0);
        assert_eq!(doc.sheet.get(sel[0]).unwrap().y, 44.0);
        assert_eq!(doc.sheet.get(sel[1]).unwrap().x, 64.0);
        assert_eq!(doc.sheet.get(sel[1]).unwrap().y, 84.0);
    }
}
