//! Editable print layout for a worksheet report.

use crate::{
    model::{Kind, PlotKind, PlotSpec, Region},
    render::{self, Typesetter},
    sheet_view::{Doc, ViewMode},
    theme::Theme,
};
use calcnote::{
    math::Stmt,
    report::{self, Block},
};
use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Key, Pos2, Rect, Sense, Stroke, TextEdit, pos2, vec2,
};
use std::sync::Arc;

const INK: Color32 = Color32::from_gray(17);

#[derive(Clone, Copy)]
pub enum Export {
    Word,
    Pdf,
}

enum Action {
    Edit(u64),
    Finish(u64),
    Text(u64, String),
    Plot(u64, PlotSpec),
    Move(u64, bool),
    Delete(u64),
}

enum Content {
    Line(Arc<egui::Galley>, f32, bool),
    TocLine(Arc<egui::Galley>, f32, Option<usize>),
    Formula(render::MB, f32, usize),
    Cells(Vec<String>),
    Figure(egui::TextureHandle, egui::Vec2),
    Edit(Kind),
}

struct Piece {
    id: Option<u64>,
    height: f32,
    content: Content,
}

pub fn show(ui: &mut egui::Ui, doc: &mut Doc, theme: &Theme, enabled: bool) -> Option<Export> {
    let mut export = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("← Back to Sheet").clicked() {
            doc.view_mode = ViewMode::Sheet;
            doc.preview_editing = None;
        }
        ui.checkbox(
            &mut doc.preview_gost,
            "ГОСТ 7.32 (14 pt, 1.5×, 30/15/20/20 мм)",
        );
        if ui.button("−").clicked() {
            doc.preview_zoom = (doc.preview_zoom - 0.1).max(0.65);
        }
        if ui
            .button(format!("{:.0}%", doc.preview_zoom * 100.0))
            .clicked()
        {
            doc.preview_zoom = 1.0;
        }
        if ui.button("+").clicked() {
            doc.preview_zoom = (doc.preview_zoom + 0.1).min(1.5);
        }
        ui.separator();
        for (label, kind) in [
            ("+ Text", Kind::Text),
            ("+ Math", Kind::Math),
            ("+ Plot", Kind::Plot),
        ] {
            if ui.button(label).clicked() {
                doc.append_in_preview(kind, "");
            }
        }
        if ui.button("Export .docx…").clicked() {
            export = Some(Export::Word);
        }
        if ui.button("Export .pdf…").clicked() {
            export = Some(Export::Pdf);
        }
    });
    if doc.view_mode == ViewMode::Sheet {
        return None;
    }
    if doc.needs_calc {
        doc.recalc();
    }
    if enabled && doc.preview_editing.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
        doc.preview_editing = None;
    }

    let zoom = doc.preview_zoom;
    let gost = doc.preview_gost;
    let (left, right, top, bottom) = report::margins(gost);
    let (left, right, top, bottom) = (left * zoom, right * zoom, top * zoom, bottom * zoom);
    let size = vec2(report::A4_WIDTH, report::A4_HEIGHT) * zoom;
    let width = size.x - left - right;
    let family = |bold| {
        if gost {
            report_font(ui.ctx(), bold)
        } else {
            FontFamily::Proportional
        }
    };
    let font = FontId::new(if gost { 14.0 } else { 12.0 } * zoom, family(false));
    let heading_font = FontId::new(font.size, report_font(ui.ctx(), true));
    let line_height = font.size * if gost { 1.5 } else { 1.2 };
    let mut light = Theme::light().palette();
    light.var = INK;
    light.num = INK;
    light.op = INK;
    light.func = INK;
    light.unit = INK;
    light.result = INK;
    let painter = ui.painter().clone();
    let typesetter = Typesetter {
        painter: &painter,
        pal: &light,
    };
    let mut layout = Layout {
        width,
        zoom,
        line_height,
        font: &font,
        heading_font: &heading_font,
        typesetter: &typesetter,
        pieces: Vec::new(),
    };
    layout.text(
        None,
        &doc.title(),
        &FontId::new(18.0 * zoom, family(true)),
        0.0,
        true,
    );
    let mut text_blocks = Vec::new();
    let ordered: Vec<_> = doc
        .sheet
        .ordered_region_indices()
        .into_iter()
        .map(|index| {
            let start = text_blocks.len();
            let region = &doc.sheet.regions[index];
            if region.kind == Kind::Text {
                text_blocks.extend(report::text_blocks(&region.text));
            }
            (index, start..text_blocks.len())
        })
        .collect();
    let (marker, headings) = report::outline(&text_blocks);
    let mut positions = vec![0; text_blocks.len()];
    if marker.is_none() {
        layout.contents(None, &headings, gost);
    }
    let mut figures = 0;
    let mut equations = 0;
    for (index, indices) in ordered {
        let region = &doc.sheet.regions[index];
        let (id, kind) = (region.id, region.kind);
        let editing = doc.preview_editing == Some(id);
        if editing && !matches!(kind, Kind::Plot | Kind::Math) {
            for index in indices {
                positions[index] = layout.pieces.len();
            }
            layout.editor(id, kind);
            continue;
        }
        if editing && kind == Kind::Math {
            layout.editor(id, kind);
        }
        match kind {
            Kind::Text => {
                for index in indices {
                    if marker == Some(index) && !headings.is_empty() {
                        layout.contents(Some(id), &headings, gost);
                        continue;
                    }
                    positions[index] = layout.pieces.len();
                    if let Block::Text { text, heading } = &text_blocks[index] {
                        layout.text(
                            Some(id),
                            text,
                            if heading.is_some() {
                                &heading_font
                            } else {
                                &font
                            },
                            if gost { 35.43 * zoom } else { 0.0 },
                            false,
                        );
                    }
                }
                if region.text.trim().is_empty() {
                    layout.text(Some(id), "Text", &font, 0.0, false);
                }
            }
            Kind::Math => {
                layout.formula(doc, region, gost, &mut equations);
            }
            Kind::Plot | Kind::Image => {
                let texture = figure_texture(ui.ctx(), doc, index);
                let region = &doc.sheet.regions[index];
                let spec = region.plot.as_ref();
                if let Some(texture) = texture {
                    figures += 1;
                    let actual = texture.size_vec2();
                    let k = (width / actual.x)
                        .min(410.0 * zoom / actual.y)
                        .min(0.75 * zoom);
                    layout.pieces.push(Piece {
                        id: Some(id),
                        height: actual.y * k + 6.0 * zoom,
                        content: Content::Figure(texture, actual * k),
                    });
                    let title = spec.map_or_else(
                        || {
                            if region.text.is_empty() {
                                "Изображение"
                            } else {
                                &region.text
                            }
                        },
                        |p| &p.ys,
                    );
                    layout.text(
                        Some(id),
                        &format!("Рисунок {figures} — {title}"),
                        &font,
                        0.0,
                        true,
                    );
                } else {
                    let err = doc.calc.results.get(&id).and_then(|r| r.error.as_deref());
                    let placeholder = spec.map_or("Изображение", |p| &p.ys);
                    layout.text(Some(id), err.unwrap_or(placeholder), &font, 0.0, true);
                }
                if editing {
                    layout.editor(id, kind);
                }
            }
        }
    }

    let pages = report::paginate(
        layout.pieces.iter().map(|p| p.height),
        size.y - top - bottom,
    );
    let heading_pages: Vec<_> = positions
        .into_iter()
        .map(|piece| pages.partition_point(|range| range.end <= piece) + 1)
        .collect();
    let mut actions = Vec::new();
    let desk = if theme.dark {
        Color32::from_rgb(42, 45, 50)
    } else {
        Color32::from_rgb(228, 230, 235)
    };
    let scroll_id = egui::Id::unique(("word_preview", &doc.rel));
    egui::Frame::new().fill(desk).show(ui, |ui| {
        let available = ui.available_width();
        let height = ui.available_height();
        egui::ScrollArea::both()
            .id_salt(scroll_id)
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                ui.add_space(16.0);
                for (page, range) in pages.into_iter().enumerate() {
                    let w = available.max(size.x + 32.0);
                    let (outer, _) = ui.allocate_exact_size(vec2(w, size.y + 20.0), Sense::hover());
                    if !ui.is_rect_visible(outer)
                        && !range.clone().any(|i| {
                            matches!(layout.pieces[i].content, Content::Edit(_))
                                && doc.preview_focus
                        })
                    {
                        continue;
                    }
                    let paper = Rect::from_min_size(
                        pos2(outer.center().x - size.x / 2.0, outer.top()),
                        size,
                    );
                    ui.painter().rect_filled(
                        paper.translate(vec2(2.0, 3.0)),
                        1.0,
                        Color32::from_black_alpha(65),
                    );
                    ui.painter().rect(
                        paper,
                        0.0,
                        Color32::WHITE,
                        Stroke::new(1.0, Color32::from_gray(193)),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        pos2(paper.center().x, paper.bottom() - bottom * 0.5),
                        Align2::CENTER_CENTER,
                        (page + 1).to_string(),
                        FontId::proportional(11.0 * zoom),
                        INK,
                    );
                    let mut y = paper.top() + top;
                    let body_x = paper.left() + left;
                    for i in range {
                        let piece = &layout.pieces[i];
                        let rect = Rect::from_min_size(pos2(body_x, y), vec2(width, piece.height));
                        let id = scroll_id.with(i);
                        paint_piece(
                            ui,
                            doc,
                            piece,
                            rect,
                            id,
                            &typesetter,
                            &font,
                            zoom,
                            &heading_pages,
                            &mut actions,
                        );
                        y += piece.height;
                    }
                }
            });
    });
    if !enabled {
        return None;
    }
    for action in actions {
        match action {
            Action::Edit(id) if doc.preview_editing != Some(id) => {
                doc.snapshot();
                doc.preview_editing = Some(id);
                doc.preview_focus = true;
            }
            Action::Edit(_) => {}
            Action::Finish(id) => {
                if doc.preview_editing == Some(id) {
                    doc.preview_editing = None;
                }
            }
            Action::Text(id, text) => {
                if let Some(region) = doc.sheet.get_mut(id) {
                    region.text = text;
                }
                doc.changed();
                doc.recalc();
                ui.ctx().request_repaint();
            }
            Action::Plot(id, plot) => {
                if let Some(region) = doc.sheet.get_mut(id) {
                    region.plot = Some(plot);
                }
                doc.changed();
                doc.recalc();
                ui.ctx().request_repaint();
            }
            Action::Move(id, down) => move_region(doc, id, down),
            Action::Delete(id) => {
                doc.preview_editing = None;
                doc.delete(id);
                doc.recalc();
            }
        }
    }
    export
}

struct Layout<'a> {
    width: f32,
    zoom: f32,
    line_height: f32,
    font: &'a FontId,
    heading_font: &'a FontId,
    typesetter: &'a Typesetter<'a>,
    pieces: Vec<Piece>,
}

impl Layout<'_> {
    fn text(&mut self, id: Option<u64>, text: &str, font: &FontId, indent: f32, center: bool) {
        for (line, hang) in self.lines(text, font, indent, self.width) {
            self.pieces.push(Piece {
                id,
                height: self.line_height.max(line.size().y),
                content: Content::Line(line, hang, center),
            });
        }
    }

    fn lines(
        &self,
        text: &str,
        font: &FontId,
        indent: f32,
        width: f32,
    ) -> Vec<(Arc<egui::Galley>, f32)> {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = width;
        job.append(text, indent, egui::TextFormat::simple(font.clone(), INK));
        let galley = self.typesetter.painter.layout_job(job);
        galley
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let hang = if i == 0 { indent } else { 0.0 };
                let line = self
                    .typesetter
                    .painter
                    .layout_no_wrap(row.text(), font.clone(), INK);
                (line, hang)
            })
            .collect()
    }

    fn contents(&mut self, id: Option<u64>, headings: &[report::Heading<'_>], gost: bool) {
        if headings.is_empty() {
            return;
        }
        let title = if gost {
            "СОДЕРЖАНИЕ"
        } else {
            "Оглавление"
        };
        self.text(id, title, self.heading_font, 0.0, true);
        for heading in headings {
            let indent = f32::from(heading.level - 1) * 14.0 * self.zoom;
            let lines = self.lines(
                heading.title,
                self.font,
                0.0,
                self.width - indent - 42.0 * self.zoom,
            );
            let last = lines.len().saturating_sub(1);
            for (index, (line, _)) in lines.into_iter().enumerate() {
                let page = (index == last).then_some(heading.block);
                self.pieces.push(Piece {
                    id: None,
                    height: self.line_height,
                    content: Content::TocLine(line, indent, page),
                });
            }
        }
    }

    fn editor(&mut self, id: u64, kind: Kind) {
        let lines = match kind {
            Kind::Text => 6.0,
            Kind::Plot => 5.0,
            _ => 1.0,
        };
        let height = lines * self.line_height.max(20.0) + 10.0 * self.zoom;
        self.pieces.push(Piece {
            id: Some(id),
            height,
            content: Content::Edit(kind),
        });
    }

    fn formula(&mut self, doc: &Doc, region: &Region, gost: bool, number: &mut usize) {
        let id = Some(region.id);
        let result = doc.calc.results.get(&region.id);
        if let Some(stmt) = result.and_then(|r| r.stmt.as_ref()) {
            let n = if gost
                && !matches!(stmt, Stmt::Bare(calcnote::math::Expr::Var(name)) if name == "Given")
            {
                *number += 1;
                *number
            } else {
                0
            };
            let expr = if let Stmt::SymEval { expr, modifiers } = stmt {
                render::symbolic_box(expr, modifiers, result.and_then(|r| r.sym_shown.as_ref()))
            } else {
                render::report_box(
                    stmt,
                    result.and_then(|r| r.shown.as_ref()),
                    region.decimals.unwrap_or(doc.sheet.decimals),
                )
            };
            if let Block::Formula {
                text,
                table: Some(rows),
                ..
            } = report::formula(region, doc.sheet.decimals, result)
            {
                let text = if n > 0 {
                    format!("{text}   ({n})")
                } else {
                    text
                };
                self.text(id, &text, self.font, 0.0, true);
                for row in rows {
                    self.pieces.push(Piece {
                        id,
                        height: self.line_height + self.zoom,
                        content: Content::Cells(row),
                    });
                }
            } else {
                let initial = self.typesetter.measure(&expr, self.font.size);
                let limit = self.width - 44.0 * self.zoom;
                let size = self.font.size * (limit / initial.w.max(1.0)).clamp(0.20, 1.0);
                let extents = self.typesetter.measure(&expr, size);
                self.pieces.push(Piece {
                    id,
                    height: (extents.asc + extents.desc + self.line_height).max(self.line_height),
                    content: Content::Formula(expr, size, n),
                });
            }
        } else {
            let text = if region.text.is_empty() {
                "Formula"
            } else {
                &region.text
            };
            self.text(id, text, self.heading_font, 0.0, true);
        }
        if let Some(error) = result.and_then(|r| r.error.as_deref()) {
            self.text(id, error, self.font, 0.0, false);
        }
    }
}

fn paint_piece(
    ui: &mut egui::Ui,
    doc: &mut Doc,
    piece: &Piece,
    rect: Rect,
    id: egui::Id,
    typesetter: &Typesetter<'_>,
    font: &FontId,
    zoom: f32,
    heading_pages: &[usize],
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    match &piece.content {
        Content::Line(line, indent, center) => {
            let x = if *center {
                rect.center().x - line.size().x * 0.5
            } else {
                rect.left() + indent
            };
            painter.galley(pos2(x, rect.top()), line.clone(), INK);
        }
        Content::TocLine(line, indent, block) => {
            let x = rect.left() + indent;
            painter.galley(pos2(x, rect.top()), line.clone(), INK);
            if let Some(block) = block {
                let number =
                    painter.layout_no_wrap(heading_pages[*block].to_string(), font.clone(), INK);
                let dot = painter.layout_no_wrap(".".into(), font.clone(), INK);
                let right = rect.right() - number.size().x;
                let width = right - x - line.size().x;
                let n = (width / dot.size().x).floor() as usize;
                if n > 2 {
                    let dots = painter.layout_no_wrap(".".repeat(n - 2), font.clone(), INK);
                    painter.galley(
                        pos2(right - dot.size().x - dots.size().x, rect.top()),
                        dots,
                        INK,
                    );
                }
                painter.galley(pos2(right, rect.top()), number, INK);
            }
        }
        Content::Formula(expr, size, number) => {
            let metrics = typesetter.measure(expr, *size);
            let clipped = Typesetter {
                painter: &painter,
                pal: typesetter.pal,
            };
            let baseline = rect.center().y + (metrics.asc - metrics.desc) * 0.5;
            clipped.paint(expr, rect.center().x - metrics.w * 0.5, baseline, *size);
            if *number > 0 {
                painter.text(
                    pos2(rect.right(), baseline),
                    Align2::RIGHT_BOTTOM,
                    format!("({number})"),
                    font.clone(),
                    INK,
                );
            }
        }
        Content::Cells(row) => {
            let width = rect.width() / row.len().max(1) as f32;
            let small = FontId::new((font.size * 0.85).min(width * 0.5), font.family.clone());
            for (i, cell) in row.iter().enumerate() {
                let bounds = Rect::from_min_size(
                    rect.min + vec2(width * i as f32, 0.0),
                    vec2(width, rect.height()),
                );
                painter.rect_stroke(
                    bounds,
                    0.0,
                    Stroke::new(0.5, Color32::from_gray(183)),
                    egui::StrokeKind::Inside,
                );
                painter
                    .with_clip_rect(bounds.intersect(painter.clip_rect()))
                    .text(
                        bounds.right_center() - vec2(3.0, 0.0),
                        Align2::RIGHT_CENTER,
                        cell,
                        small.clone(),
                        INK,
                    );
            }
        }
        Content::Figure(texture, size) => {
            let at = Rect::from_min_size(pos2(rect.center().x - size.x / 2.0, rect.top()), *size);
            painter.image(
                texture.id(),
                at,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        Content::Edit(kind) => {
            if let Some(region) = piece.id {
                edit_piece(ui, doc, region, *kind, rect, font, actions);
            }
            return;
        }
    }
    let Some(region) = piece.id else {
        return;
    };
    let response = ui.interact(rect, id.with("block"), Sense::click());
    if response.clicked() {
        actions.push(Action::Edit(region));
    }
    let side = (17.0 * zoom).min(rect.height());
    let controls = Rect::from_min_size(
        pos2(rect.left() - 3.0 * side - 3.0, rect.top()),
        vec2(3.0 * side, side),
    );
    if ui.rect_contains_pointer(rect.union(controls)) {
        for (i, (glyph, tip, action)) in [
            ("↑", "Move up", Action::Move(region, false)),
            ("↓", "Move down", Action::Move(region, true)),
            ("×", "Delete block", Action::Delete(region)),
        ]
        .into_iter()
        .enumerate()
        {
            let r =
                Rect::from_min_size(controls.min + vec2(i as f32 * side, 0.0), vec2(side, side));
            let response = ui
                .interact(r, id.with(("action", i)), Sense::click())
                .on_hover_text(tip);
            ui.painter().rect_filled(
                r.shrink(1.0),
                2.0,
                Color32::from_gray(if response.hovered() { 221 } else { 240 }),
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(side * 0.75),
                INK,
            );
            if response.clicked() {
                actions.push(action);
            }
        }
    }
}

fn edit_piece(
    ui: &mut egui::Ui,
    doc: &mut Doc,
    id: u64,
    kind: Kind,
    rect: Rect,
    font: &FontId,
    actions: &mut Vec<Action>,
) {
    let Some(region) = doc.sheet.get(id) else {
        return;
    };
    let mut text = region.text.clone();
    let mut plot = region.plot.clone().unwrap_or_default();
    let focus = std::mem::take(&mut doc.preview_focus);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .id_salt(("preview_edit", id)),
        |ui| {
            if focus {
                ui.scroll_to_rect(rect, None);
            }
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.style_mut().visuals = egui::Visuals::light();
            ui.visuals_mut().override_text_color = Some(INK);
            if kind == Kind::Plot {
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Y");
                    let r = ui
                        .add(TextEdit::singleline(&mut plot.ys).desired_width(rect.width() * 0.82));
                    changed |= r.changed();
                    if focus {
                        r.request_focus();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("X min");
                    changed |= ui
                        .add(
                            TextEdit::singleline(&mut plot.xmin).desired_width(rect.width() * 0.25),
                        )
                        .changed();
                    ui.label("X max");
                    changed |= ui
                        .add(
                            TextEdit::singleline(&mut plot.xmax).desired_width(rect.width() * 0.25),
                        )
                        .changed();
                });
                let original = plot.effective_kind();
                let mut kind = original;
                egui::ComboBox::from_id_salt("plot_kind")
                    .selected_text(format!("{kind:?}"))
                    .show_ui(ui, |ui| {
                        for option in [
                            PlotKind::Xy,
                            PlotKind::Surface3d,
                            PlotKind::Polar,
                            PlotKind::Contour,
                            PlotKind::Scatter3d,
                            PlotKind::Bar3d,
                            PlotKind::VectorField,
                        ] {
                            ui.selectable_value(&mut kind, option, format!("{option:?}"));
                        }
                    });
                if kind != original {
                    plot.kind = kind;
                    plot.is_3d = kind.orbits();
                    changed = true;
                }
                if ui.button("Done").clicked() {
                    actions.push(Action::Finish(id));
                }
                if changed {
                    actions.push(Action::Plot(id, plot));
                }
            } else {
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = width;
                    let mut format = egui::TextFormat::simple(font.clone(), INK);
                    format.line_height = Some(font.size * if doc.preview_gost { 1.5 } else { 1.2 });
                    job.append(text.as_str(), 0.0, format);
                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                };
                let edit = if kind == Kind::Text {
                    TextEdit::multiline(&mut text)
                        .desired_rows(5)
                        .layouter(&mut layouter)
                } else {
                    TextEdit::singleline(&mut text)
                };
                let edit = edit
                    .frame(egui::Frame::NONE)
                    .font(font.clone())
                    .text_color(INK)
                    .desired_width(rect.width());
                let response = if kind == Kind::Text {
                    egui::ScrollArea::vertical()
                        .max_height(rect.height())
                        .show(ui, |ui| ui.add(edit))
                        .inner
                } else {
                    ui.add(edit)
                };
                if focus {
                    response.request_focus();
                }
                if response.changed() {
                    actions.push(Action::Text(id, text));
                }
                let enter = kind != Kind::Text && ui.input(|i| i.key_pressed(Key::Enter));
                if (!focus && response.clicked_elsewhere()) || enter {
                    actions.push(Action::Finish(id));
                }
            }
        },
    );
}

fn figure_texture(ctx: &egui::Context, doc: &mut Doc, index: usize) -> Option<egui::TextureHandle> {
    let region = &doc.sheet.regions[index];
    let id = region.id;
    if let Some((rev, texture)) = doc.preview_textures.get(&id)
        && *rev == doc.calc_rev
    {
        return texture.clone();
    }
    let png = if let Some(image) = &region.image {
        calcnote::xmcd::base64_decode(&image.png_b64).ok()
    } else {
        let default;
        let spec = if let Some(spec) = &region.plot {
            spec
        } else {
            default = PlotSpec::default();
            &default
        };
        doc.calc
            .results
            .get(&id)
            .and_then(|r| r.plot.as_ref())
            .and_then(|data| {
                calcnote::plot_render::render_data_png(spec, data, 800, 500, true).ok()
            })
            .or_else(|| {
                spec.preview_png_b64
                    .as_ref()
                    .and_then(|s| calcnote::xmcd::base64_decode(s).ok())
            })
    };
    let texture = png
        .and_then(|png| image::load_from_memory(&png).ok())
        .map(|image| {
            let rgba = image.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            ctx.load_texture(
                format!("report/{}/{id}", doc.rel.display()),
                egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        });
    doc.preview_textures
        .insert(id, (doc.calc_rev, texture.clone()));
    texture
}

fn move_region(doc: &mut Doc, id: u64, down: bool) {
    let order = doc.sheet.order();
    let Some(pos) = order.iter().position(|&i| i == id) else {
        return;
    };
    let next = if down {
        pos.checked_add(1)
    } else {
        pos.checked_sub(1)
    };
    let Some(other) = next.and_then(|i| order.get(i)).copied() else {
        return;
    };
    doc.snapshot();
    let a = doc.sheet.get(id).unwrap().clone();
    let b = doc.sheet.get(other).unwrap().clone();
    let region = doc.sheet.get_mut(id).unwrap();
    region.y = b.y;
    if a.y == b.y {
        region.x = b.x;
    }
    let region = doc.sheet.get_mut(other).unwrap();
    region.y = a.y;
    if a.y == b.y {
        region.x = a.x;
    }
    if (a.x, a.y) == (b.x, b.y) {
        let a = doc.sheet.regions.iter().position(|r| r.id == id).unwrap();
        let b = doc
            .sheet
            .regions
            .iter()
            .position(|r| r.id == other)
            .unwrap();
        doc.sheet.regions.swap(a, b);
    }
    doc.changed();
    doc.recalc();
}

fn report_font(ctx: &egui::Context, bold: bool) -> FontFamily {
    let name = if bold {
        "report-serif-bold"
    } else {
        "report-serif"
    };
    let family = FontFamily::Name(name.into());
    if ctx.fonts(|fonts| fonts.families().contains(&family)) {
        family
    } else {
        FontFamily::Proportional
    }
}
