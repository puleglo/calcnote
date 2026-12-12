//! The window around the worksheet: ribbon, file explorer, tabs, side panels, status bar and dialogs.

use crate::app::{App, COMMANDS, Cmd, ExportFormat, LeftTab, RightTab, VaultClipMode, sheet_area};
use crate::func_catalog::{CATEGORIES, FUNCTIONS};
use crate::model::Kind;
use crate::theme::Theme;
use crate::vault;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Rect, RichText, Sense, Stroke,
    TextEdit, pos2, vec2,
};
use std::collections::HashSet;
use std::path::PathBuf;

fn icon_button(ui: &mut egui::Ui, th: &Theme, glyph: &str, tip: &str, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let fill = if active { th.accent_soft } else if resp.hovered() { th.hover } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 6.0, fill);
    let col = if active { th.accent } else if resp.hovered() { th.text } else { th.muted };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(17.0), col);
    resp.on_hover_text(tip)
}

fn small_icon(ui: &mut egui::Ui, th: &Theme, glyph: &str, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 5.0, th.hover);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), if resp.hovered() { th.text } else { th.muted });
    resp.on_hover_text(tip)
}

/// A full-width row in a list, Obsidian style.
fn list_row(ui: &mut egui::Ui, th: &Theme, indent: f32, text: &str, active: bool, muted: bool) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click_and_drag());
    let fill = if active { th.accent_soft } else if resp.hovered() { th.hover } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 5.0, fill);
    let col = if muted { th.muted } else if active { th.text } else { th.text.gamma_multiply(0.92) };
    let clip = ui.painter().with_clip_rect(rect.shrink(2.0));
    clip.text(pos2(rect.min.x + 8.0 + indent, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(13.5), col);
    resp
}

fn palette_buttons<'a>(
    ui: &mut egui::Ui, th: &Theme, items: &[(&str, &'a str, &str)],
) -> Option<&'a str> {
    let width = ui.available_width();
    let font = FontId::proportional(14.0);
    let mut insertion = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for &(label, ins, tip) in items {
            let galley = ui.painter().layout(
                label.to_owned(), font.clone(), th.text, (width - 16.0).max(1.0),
            );
            let size = vec2(
                (galley.size().x + 16.0).max(46.0).min(width),
                (galley.size().y + 8.0).max(30.0),
            );
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let fill = if resp.hovered() { th.hover } else { th.page };
            let color = if resp.hovered() { th.accent } else { th.text };
            ui.painter().rect(rect, CornerRadius::same(5), fill, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
            let origin = rect.center() - galley.size() / 2.0;
            ui.painter().galley_with_override_text_color(origin, galley, color);
            let resp = resp.on_hover_text(format!("{tip}   ·   inserts  {}", ins.replace('‸', "")));
            if resp.clicked() {
                insertion = Some(ins);
            }
        }
    });
    insertion
}

#[cfg(test)]
#[test]
fn palette_labels_fit_buttons_at_narrow_and_wide_panel_sizes() {
    let theme = Theme::dark();
    let group = PALETTE.iter().find(|(name, _)| *name == "Symbolic").unwrap().1;
    for width in [140.0, 220.0, 440.0] {
        let ctx = egui::Context::default();
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 600.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(viewport), ..Default::default() }, |ui| {
            palette_buttons(ui, &theme, group);
        });
        out.textures_delta.clear();
        let buttons: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(rect) if rect.fill == theme.page => Some(rect.rect),
            _ => None,
        }).collect();
        let labels: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        }).collect();
        assert_eq!(buttons.len(), group.len());
        assert_eq!(labels.len(), group.len());
        for ((button, label), item) in buttons.iter().zip(labels).zip(group) {
            assert!(viewport.contains_rect(*button), "{item:?} at width {width}: {button:?}");
            assert!(button.shrink(2.0).contains_rect(label.visual_bounding_rect()), "{item:?} at width {width}");
            assert_eq!(label.galley.text(), item.0);
        }
        for (i, button) in buttons.iter().enumerate() {
            assert!(buttons[..i].iter().all(|other| !button.intersects(*other)));
        }
    }
}

const PALETTE: &[(&str, &[(&str, &str, &str)])] = &[
    ("Symbolic", &[
        ("→", " -> ", "symbolic evaluation"),
        ("simplify", " -> simplify", "simplify the expression"),
        ("expand", " -> expand", "expand products and powers"),
        ("factor", " -> factor", "factor the expression"),
        ("collect", " -> collect, ‸", "collect coefficients by variable"),
        ("coeffs", " -> coeffs, ‸", "polynomial coefficients"),
        ("parfrac", " -> parfrac, ‸", "partial fractions"),
        ("numer", " -> numer", "numerator over a common denominator"),
        ("denom", " -> denom", "common denominator"),
        ("solve", " -> solve, ‸", "solve for a variable"),
        ("series", " -> series, ‸, 5", "Taylor series"),
        ("substitute", " -> substitute, ‸ = 0", "replace a symbolic variable"),
        ("float", " -> float, 6", "approximate to six significant digits"),
        ("explicit", " -> explicit", "substitute worksheet definitions"),
        ("laplace", " -> laplace, ‸", "Laplace transform"),
        ("invlaplace", " -> invlaplace, ‸", "inverse Laplace transform"),
        ("fourier", " -> fourier, ‸", "Fourier transform"),
        ("invfourier", " -> invfourier, ‸", "inverse Fourier transform"),
    ]),
    ("Calculator", &[
        ("+", "+", "add"), ("−", "-", "subtract"), ("×", "*", "multiply"), ("÷", "/", "divide"),
        ("xⁿ", "^", "power"), ("√", "sqrt(‸)", "square root"), ("( )", "(‸)", "parentheses"), ("|x|", "|‸|", "absolute value / determinant"),
        ("π", "π", "pi"), ("e", "e", "Euler's number"), ("n!", "!", "factorial"), ("10ⁿ", "e", "scientific notation, e.g. 3e8"),
        ("sin", "sin(‸)", "sine"), ("cos", "cos(‸)", "cosine"), ("tan", "tan(‸)", "tangent"), ("ln", "ln(‸)", "natural log"),
        ("i", "1i", "imaginary unit"),
    ]),
    ("Evaluation", &[
        (":=", " := ", "define"), ("=", " =", "evaluate"), ("f(x)", "f(x) := ‸", "define a function"), ("<", " < ", "less than"),
        ("≤", " <= ", "at most"), ("≥", " >= ", "at least"), ("≠", " != ", "not equal"), ("⊕", "⊕", "exclusive OR"),
        ("if", "prog(if(‸, a); otherwise(b))", "stacked Mathcad if / otherwise block"),
    ]),
    ("Programming", &[
        ("prog", "prog(‸)", "program block / add line (])"),
        ("←", "x <- ‸", "local assignment ({)"),
        ("if", "if(‸, a)", "conditional branch (})"),
        ("else", "otherwise(‸)", "otherwise branch (Ctrl+Shift+])"),
        ("for", "for(i, 1..n, ‸)", "for loop (Ctrl+Shift+')"),
        ("while", "while(‸, a)", "while loop (Ctrl+])"),
        ("break", "break", "exit the loop"),
        ("continue", "continue", "start the next iteration"),
        ("on error", "on_error(‸, ▪)", "evaluate a fallback when an error occurs"),
        ("return", "return(‸)", "return value (Ctrl+Shift+\\)"),
    ]),
    ("Calculus", &[
        ("Σ", "sum(‸, i, 1, n)", "sum over i from 1 to n"), ("Π", "prod(‸, i, 1, n)", "product"), ("∫", "int(‸, x, a, b)", "definite integral"),
        ("d/dx", "deriv(‸, x, a)", "derivative at x = a"), ("root", "root(‸, x, guess)", "solve f(x) = 0 near a guess"), ("m..n", "0..10", "range of values"),
    ]),
    ("Matrix", &[
        ("[ ]", "[‸, 0; 0, 0]", "matrix: commas between columns, ; between rows"), ("v", "[‸; 0; 0]", "column vector"), ("Mᵀ", "^T", "transpose"),
        ("M⁻¹", "^-1", "inverse"), ("|M|", "det(‸)", "determinant"), ("I", "identity(3)", "identity matrix"), ("vᵢ", "[‸]", "index (starts at 0)"),
        ("×", "cross(‸, b)", "cross product"),
    ]),
    ("Greek", &[
        ("α", "α", "alpha"), ("β", "β", "beta"), ("γ", "γ", "gamma"), ("δ", "δ", "delta"),
        ("ε", "ε", "epsilon"), ("ζ", "ζ", "zeta"), ("η", "η", "eta"), ("θ", "θ", "theta"),
        ("ι", "ι", "iota"), ("κ", "κ", "kappa"), ("λ", "λ", "lambda"), ("μ", "μ", "mu"),
        ("ν", "ν", "nu"), ("ξ", "ξ", "xi"), ("ο", "ο", "omicron"), ("π", "π", "pi (3.14159…)"),
        ("ρ", "ρ", "rho"), ("σ", "σ", "sigma"), ("τ", "τ", "tau"), ("υ", "υ", "upsilon"),
        ("φ", "φ", "phi"), ("χ", "χ", "chi"), ("ψ", "ψ", "psi"), ("ω", "ω", "omega"),
        ("Α", "Α", "Alpha"), ("Β", "Β", "Beta"), ("Γ", "Γ", "Gamma"), ("Δ", "Δ", "Delta"),
        ("Ε", "Ε", "Epsilon"), ("Ζ", "Ζ", "Zeta"), ("Η", "Η", "Eta"), ("Θ", "Θ", "Theta"),
        ("Ι", "Ι", "Iota"), ("Κ", "Κ", "Kappa"), ("Λ", "Λ", "Lambda"), ("Μ", "Μ", "Mu"),
        ("Ν", "Ν", "Nu"), ("Ξ", "Ξ", "Xi"), ("Ο", "Ο", "Omicron"), ("Π", "Π", "Pi"),
        ("Ρ", "Ρ", "Rho"), ("Σ", "Σ", "Sigma"), ("Τ", "Τ", "Tau"), ("Υ", "Υ", "Upsilon"),
        ("Φ", "Φ", "Phi"), ("Χ", "Χ", "Chi"), ("Ψ", "Ψ", "Psi"), ("Ω", "Ω", "Omega"),
    ]),
    ("Units", &[
        ("m", " m", "metre"), ("mm", " mm", "millimetre"), ("km", " km", "kilometre"), ("kg", " kg", "kilogram"),
        ("s", " s", "second"), ("hr", " hr", "hour"), ("N", " N", "newton"), ("kN", " kN", "kilonewton"),
        ("J", " J", "joule"), ("W", " W", "watt"), ("Pa", " Pa", "pascal"), ("MPa", " MPa", "megapascal"),
        ("V", " V", "volt"), ("A", " A", "ampere"), ("deg", " deg", "degree"), ("ft", " ft", "foot"),
    ]),
];

enum VaultAction {
    Select(PathBuf, Modifiers),
    Folder(PathBuf),
    Stage(VaultClipMode, Option<PathBuf>),
    Paste(PathBuf),
    Delete(Option<PathBuf>),
    Drag(PathBuf),
    New(PathBuf),
    Rename(PathBuf),
    SelectAll,
    Clear,
}

impl App {
    pub fn chrome(&mut self, ui: &mut egui::Ui) {
        let th = self.theme.clone();
        let ctx = ui.ctx().clone();

        // Ribbon.
        egui::Panel::left("ribbon")
            .exact_size(46.0)
            .resizable(false)
            .frame(Frame::new().fill(th.side).inner_margin(Margin::symmetric(7, 8)).stroke(Stroke::new(1.0, th.border)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if icon_button(ui, &th, "🗀", "Files", self.left_open && self.left_tab == LeftTab::Files).clicked() {
                    if self.left_open && self.left_tab == LeftTab::Files {
                        self.left_open = false;
                    } else {
                        self.left_open = true;
                        self.left_tab = LeftTab::Files;
                    }
                }
                if icon_button(ui, &th, "🔍", "Search (Ctrl+Shift+F)", self.left_open && self.left_tab == LeftTab::Search).clicked() {
                    if self.left_open && self.left_tab == LeftTab::Search {
                        self.left_open = false;
                    } else {
                        self.run(Cmd::Search, &ctx);
                    }
                }
                if icon_button(ui, &th, "✚", "New worksheet (Ctrl+N)", false).clicked() {
                    self.run(Cmd::NewSheet, &ctx);
                }
                if icon_button(ui, &th, "⌘", "Command palette (Ctrl+P)", self.cmd_open && !self.cmd_files).clicked() {
                    self.cmd_open = true;
                    self.cmd_files = false;
                    self.cmd_query.clear();
                    self.cmd_index = 0;
                }
                if icon_button(ui, &th, "📈", "Insert graph", false).clicked() {
                    self.run(Cmd::InsertPlot, &ctx);
                }
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    let g = if th.dark { "☀" } else { "🌙" };
                    if icon_button(ui, &th, g, "Switch light / dark theme", false).clicked() {
                        self.run(Cmd::ToggleTheme, &ctx);
                    }
                    if icon_button(ui, &th, "?", "Getting started", false).clicked() {
                        let p = PathBuf::from(format!("Getting started.{}", vault::EXT));
                        if self.vault.join(&p).exists() {
                            self.open(&p);
                        } else {
                            vault::seed(&self.vault);
                            self.refresh_files();
                        }
                    }
                    if icon_button(ui, &th, "🗄", "Open another vault…", self.vault_dialog).clicked() {
                        self.run(Cmd::SwitchVault, &ctx);
                    }
                });
            });

        if self.left_open {
            egui::Panel::left("left")
                .resizable(true)
                .default_size(250.0)
                .size_range(180.0..=480.0)
                .frame(Frame::new().fill(th.side).inner_margin(Margin::symmetric(8, 8)).stroke(Stroke::new(1.0, th.border)))
                .show(ui, |ui| self.left_panel(ui, &th));
        }
        if self.right_open {
            egui::Panel::right("right")
                .resizable(true)
                .default_size(272.0)
                .size_range(200.0..=480.0)
                .frame(Frame::new().fill(th.side).inner_margin(Margin::symmetric(10, 8)).stroke(Stroke::new(1.0, th.border)))
                .show(ui, |ui| self.right_panel(ui, &th));
        }

        // Status bar.
        egui::Panel::bottom("status")
            .exact_size(26.0)
            .resizable(false)
            .frame(Frame::new().fill(th.side).inner_margin(Margin::symmetric(12, 4)).stroke(Stroke::new(1.0, th.border)))
            .show(ui, |ui| {
                let upd_snapshot = self.update_state.lock().map(|g| g.clone()).unwrap_or_default();
                if matches!(upd_snapshot, crate::updater::UpdateState::Available(_)) && !self.update_prompted {
                    self.update_prompted = true;
                    self.update_dialog = true;
                }
                ui.horizontal(|ui| {
                    match &upd_snapshot {
                        crate::updater::UpdateState::Available(info) => {
                            if ui
                                .add(egui::Button::new(RichText::new(format!("⬆ Update {}", info.tag)).size(11.5).color(th.accent)).frame(false))
                                .on_hover_text("A new CalcNote version is available on GitHub")
                                .clicked()
                            {
                                self.update_dialog = true;
                            }
                        }
                        crate::updater::UpdateState::Downloading(info) => {
                            if ui
                                .add(egui::Button::new(RichText::new(format!("⬇ Downloading {}…", info.tag)).size(11.5).color(th.accent)).frame(false))
                                .clicked()
                            {
                                self.update_dialog = true;
                            }
                        }
                        crate::updater::UpdateState::Downloaded { info, .. } => {
                            if ui
                                .add(egui::Button::new(RichText::new(format!("✓ Update {} ready", info.tag)).size(11.5).color(Color32::from_rgb(0x44, 0xb3, 0x7a))).frame(false))
                                .clicked()
                            {
                                self.update_dialog = true;
                            }
                        }
                        _ => {}
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let small = |s: String| RichText::new(s).size(12.0).color(th.muted);
                        if let Some(d) = self.docs.get(self.active) {
                            ui.label(small(format!("{} decimals", d.sheet.decimals)));
                            ui.label(small(format!("calculated in {:.1} ms", d.calc.millis)));
                            ui.label(small(format!("{} definitions", d.calc.vars.len())));
                            ui.label(small(format!("{} regions", d.sheet.regions.len())));
                            let errs = d.error_count();
                            if errs > 0 {
                                ui.label(RichText::new(format!("● {errs} error{}", if errs == 1 { "" } else { "s" })).size(12.0).color(th.error));
                            } else {
                                ui.label(RichText::new("● all good").size(12.0).color(Color32::from_rgb(0x44, 0xb3, 0x7a)));
                            }
                        }
                        if let Some((msg, _)) = &self.toast {
                            ui.label(RichText::new(msg).size(12.0).color(th.accent));
                        }
                    });
                });
            });

        egui::CentralPanel::no_frame().frame(Frame::new().fill(th.page)).show(ui, |ui| {
            self.tab_bar(ui, &th);
            if self.docs.is_empty() {
                self.empty_state(ui, &th);
            } else {
                self.view_header(ui, &th);
                if self.func_dialog {
                    ui.disable();
                }
                sheet_area(self, ui);
            }
        });

        if self.cmd_open {
            self.command_palette(&ctx, &th);
        }
        if self.rename.is_some() {
            self.rename_dialog(&ctx, &th);
        }
        if self.matrix_dialog.is_some() {
            self.matrix_dialog_ui(&ctx, &th);
        }
        if self.func_dialog {
            self.function_dialog_ui(&ctx, &th);
        }
        if self.export_dialog {
            self.export_dialog_ui(&ctx, &th);
        }
        if self.vault_dialog {
            self.vault_dialog_ui(&ctx, &th);
        }
        if self.update_dialog {
            self.update_dialog_ui(&ctx, &th);
        }
        self.vault_delete_dialog(&ctx);
    }

    fn left_panel(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if small_icon(ui, th, "📝", "New worksheet").clicked() {
                self.new_sheet(&PathBuf::new());
            }
            if small_icon(ui, th, "📥", "Import .xmcd / .mcdx / .sm…").clicked() {
                self.run(Cmd::ImportXmcd, &ctx);
            }
            if small_icon(ui, th, "📤", "Export worksheet…").clicked() {
                self.run(Cmd::ExportXmcd, &ctx);
            }
            if small_icon(ui, th, "⟳", "Reload file list").clicked() {
                self.refresh_files();
            }
            if small_icon(ui, th, "⊟", "Collapse all folders").clicked() {
                for f in self.files.clone() {
                    if let Some(p) = f.parent() {
                        if !p.as_os_str().is_empty() {
                            self.collapsed.insert(p.to_path_buf());
                        }
                    }
                }
            }
        });
        ui.add_space(4.0);
        if self.left_tab == LeftTab::Search {
            self.search_panel(ui, th);
            return;
        }
        self.vault_panel_rect = Some(ui.max_rect());
        let vault_name = self.vault.file_name().map(|s| s.to_string_lossy()).unwrap_or("Vault".into());
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let dragging = !self.dragging_files.is_empty();
        let mut drop_target = None;
        let mut visible_files = Vec::new();
        let mut action = None;
        let mut seed = false;
        let root = ui.add(egui::Label::new(RichText::new(vault_name).strong().color(th.text)).sense(Sense::click()))
            .on_hover_text(self.vault.display().to_string());
        let root_rect = Rect::from_min_max(root.rect.min, pos2(ui.max_rect().right(), root.rect.bottom()));
        if root.clicked() {
            self.vault_focus = true;
            self.vault_target_dir.clear();
        }
        let can_paste = self.vault_clipboard.is_some();
        root.context_menu(|ui| {
            if can_paste && ui.button("Paste here (Ctrl+V)").clicked() {
                action = Some(VaultAction::Paste(PathBuf::new()));
                ui.close();
            }
        });
        if dragging && pointer.is_some_and(|p| root_rect.contains(p)) {
            ui.painter().rect_stroke(root_rect, 4.0, Stroke::new(1.5, th.accent), egui::StrokeKind::Inside);
            drop_target = Some(PathBuf::new());
        }
        if self.vault_selected.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(format!("Selected: {}", self.vault_selected.len()));
                for (glyph, tip, next) in [
                    ("📋", "Copy", VaultAction::Stage(VaultClipMode::Copy, None)),
                    ("✂", "Cut", VaultAction::Stage(VaultClipMode::Cut, None)),
                    ("🗑", "Delete", VaultAction::Delete(None)),
                    ("✕", "Clear", VaultAction::Clear),
                ] {
                    if small_icon(ui, th, glyph, tip).clicked() { action = Some(next); }
                }
            });
        }
        let active = self.docs.get(self.active).map(|d| d.rel.as_path());
        let cut = self.vault_clipboard.as_ref().and_then(|(mode, paths)| (*mode == VaultClipMode::Cut).then_some(paths));
        let scroll_h = (ui.available_height() - 36.0).max(80.0);
        egui::ScrollArea::vertical().max_height(scroll_h).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut shown = HashSet::new();
            for f in &self.files {
                let folder = f.parent().unwrap_or_else(|| std::path::Path::new(""));
                let comps: Vec<_> = folder.components().collect();
                let mut acc = PathBuf::new();
                let mut hidden = false;
                for (depth, c) in comps.iter().enumerate() {
                    acc.push(c);
                    let collapsed = self.collapsed.contains(&acc);
                    if shown.insert(acc.clone()) {
                        let glyph = if collapsed { "▸" } else { "▾" };
                        let label = format!("{glyph} {}", c.as_os_str().to_string_lossy());
                        let row = list_row(ui, th, depth as f32 * 14.0, &label, false, true);
                        if dragging && pointer.is_some_and(|p| row.rect.intersect(ui.clip_rect()).contains(p)) {
                            ui.painter().rect_stroke(row.rect, 5.0, Stroke::new(1.5, th.accent), egui::StrokeKind::Inside);
                            drop_target = Some(acc.clone());
                        }
                        if row.clicked() { action = Some(VaultAction::Folder(acc.clone())); }
                        row.context_menu(|ui| {
                            if ui.button("New worksheet here").clicked() {
                                action = Some(VaultAction::New(acc.clone()));
                                ui.close();
                            }
                            if can_paste && ui.button("Paste here (Ctrl+V)").clicked() {
                                action = Some(VaultAction::Paste(acc.clone()));
                                ui.close();
                            }
                        });
                    }
                    if collapsed {
                        hidden = true;
                        break;
                    }
                }
                if hidden { continue; }
                visible_files.push(f.clone());
                let selected = self.vault_selected.contains(f);
                let row = list_row(ui, th, comps.len() as f32 * 14.0, &vault::title_of(f),
                    selected || active == Some(f), cut.is_some_and(|paths| paths.contains(f)));
                if selected {
                    ui.painter().rect_stroke(row.rect, 5.0, Stroke::new(1.0, th.accent), egui::StrokeKind::Inside);
                }
                if row.drag_started() { action = Some(VaultAction::Drag(f.clone())); }
                if row.clicked() {
                    action = Some(VaultAction::Select(f.clone(), ctx.input(|i| i.modifiers)));
                }
                row.context_menu(|ui| {
                    let delete = if selected && self.vault_selected.len() > 1 {
                        format!("Delete {} files…", self.vault_selected.len())
                    } else { "Delete (Del)".into() };
                    for (label, next) in [
                        ("Open", VaultAction::Select(f.clone(), Modifiers::NONE)),
                        ("Copy (Ctrl+C)", VaultAction::Stage(VaultClipMode::Copy, Some(f.clone()))),
                        ("Cut (Ctrl+X)", VaultAction::Stage(VaultClipMode::Cut, Some(f.clone()))),
                        ("Rename…", VaultAction::Rename(f.clone())),
                        (&delete, VaultAction::Delete(Some(f.clone()))),
                    ] {
                        if ui.button(label).clicked() { action = Some(next); ui.close(); }
                    }
                    if can_paste && ui.button("Paste here (Ctrl+V)").clicked() {
                        action = Some(VaultAction::Paste(folder.to_path_buf()));
                        ui.close();
                    }
                });
            }
            if self.files.is_empty() {
                ui.label(RichText::new("No worksheets yet.").color(th.muted));
                if ui.button("Add sample worksheets").clicked() {
                    seed = true;
                }
            }
        });
        if seed {
            vault::seed(&self.vault);
            self.refresh_files();
        }
        // Obsidian-style vault switcher button pinned at the bottom of the file sidebar.
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            let w = ui.available_width().max(60.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
            let fill = if resp.hovered() || self.vault_dialog { th.hover } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(rect, 5.0, fill);
            ui.painter().rect_stroke(rect, 5.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
            let name = vault::vault_name(&self.vault);
            ui.painter().text(
                pos2(rect.left() + 8.0, rect.center().y),
                Align2::LEFT_CENTER,
                &name,
                FontId::proportional(13.0),
                th.text,
            );
            ui.painter().text(
                pos2(rect.right() - 8.0, rect.center().y),
                Align2::RIGHT_CENTER,
                "⇅",
                FontId::proportional(13.0),
                th.muted,
            );
            if resp
                .on_hover_text(format!("Open another vault…\n{}", self.vault.display()))
                .clicked()
            {
                self.vault_dialog = true;
            }
            ui.add_space(2.0);
        });
        if !self.dragging_files.is_empty() {
            if let Some(p) = pointer {
                let label = if self.dragging_files.len() == 1 {
                    vault::title_of(&self.dragging_files[0])
                } else { format!("{} files", self.dragging_files.len()) };
                let tip = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("vault_drag_chip")));
                let galley = tip.layout_no_wrap(format!("📄 {label}"), FontId::proportional(13.0), th.text);
                let chip = Rect::from_min_size(p + vec2(12.0, 8.0), galley.size() + vec2(14.0, 8.0));
                tip.rect_filled(chip, 6.0, th.side);
                tip.rect_stroke(chip, 6.0, Stroke::new(1.0, th.accent), egui::StrokeKind::Inside);
                tip.galley(chip.min + vec2(7.0, 4.0), galley, th.text);
            }
            if !ctx.input(|i| i.pointer.any_down()) {
                let sources = std::mem::take(&mut self.dragging_files);
                if let Some(dest) = drop_target {
                    self.vault_target_dir = dest.clone();
                    self.move_vault_files(&sources, &dest);
                }
            }
        }
        if self.vault_focus && !self.modal_open() && action.is_none() {
            action = ctx.input_mut(|i| {
                let mut keyboard = None;
                i.events.retain(|event| {
                    match event {
                        egui::Event::Copy => keyboard = Some(VaultAction::Stage(VaultClipMode::Copy, None)),
                        egui::Event::Cut => keyboard = Some(VaultAction::Stage(VaultClipMode::Cut, None)),
                        egui::Event::Paste(_) | egui::Event::PasteImage(_) => keyboard = Some(VaultAction::Paste(self.vault_target_dir.clone())),
                        _ => return true,
                    }
                    false
                });
                if i.consume_key(Modifiers::NONE, egui::Key::Delete) { Some(VaultAction::Delete(None)) }
                else if i.consume_key(Modifiers::COMMAND, egui::Key::A) { Some(VaultAction::SelectAll) }
                else if i.consume_key(Modifiers::NONE, egui::Key::Escape) { Some(VaultAction::Clear) }
                else { keyboard }
            });
        }
        if let Some(action) = action {
            self.vault_focus = true;
            match action {
                VaultAction::Folder(folder) => {
                    self.vault_target_dir = folder.clone();
                    if !self.collapsed.remove(&folder) { self.collapsed.insert(folder); }
                }
                VaultAction::Select(file, mods) => {
                    self.vault_target_dir = file.parent().unwrap_or_else(|| std::path::Path::new("")).to_path_buf();
                    let ctrl = mods.ctrl || mods.command;
                    if mods.shift {
                        if !ctrl { self.vault_selected.clear(); }
                        let end = visible_files.iter().position(|f| f == &file);
                        let start = self.vault_anchor.as_ref().and_then(|p| visible_files.iter().position(|f| f == p)).or(end);
                        if let (Some(a), Some(b)) = (start, end) {
                            self.vault_selected.extend(visible_files[a.min(b)..=a.max(b)].iter().cloned());
                            if self.vault_anchor.is_none() { self.vault_anchor = Some(file); }
                        }
                    } else {
                        self.vault_anchor = Some(file.clone());
                        if ctrl {
                            if !self.vault_selected.remove(&file) { self.vault_selected.insert(file); }
                        } else {
                            self.vault_selected.clear();
                            self.vault_selected.insert(file.clone());
                            self.open(&file);
                        }
                    }
                }
                VaultAction::Stage(mode, file) => {
                    let sources = self.vault_sources(file.as_deref());
                    self.stage_vault_files(mode, sources, &ctx);
                }
                VaultAction::Paste(folder) => {
                    self.vault_target_dir = folder.clone();
                    self.paste_vault_files(&folder);
                }
                VaultAction::Delete(file) => {
                    let list = self.vault_sources(file.as_deref());
                    if !list.is_empty() { self.vault_confirm_delete = Some(list); }
                }
                VaultAction::Drag(file) => self.dragging_files = self.vault_sources(Some(&file)),
                VaultAction::New(folder) => self.new_sheet(&folder),
                VaultAction::Rename(file) => self.rename = Some((file.clone(), vault::title_of(&file))),
                VaultAction::SelectAll => {
                    self.vault_anchor = visible_files.first().cloned();
                    self.vault_selected = visible_files.into_iter().collect();
                }
                VaultAction::Clear => self.clear_vault_selection(),
            }
        }
    }

    fn vault_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(targets) = self.vault_confirm_delete.as_ref() else { return; };
        let mut confirm = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("delete_vault_files")).show(ctx, |ui| {
            ui.heading(format!("Delete {} worksheet(s)?", targets.len()));
            ui.label("The selected files will be moved to the vault trash.");
            ui.horizontal(|ui| {
                confirm = ui.button("Delete").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        confirm |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Enter));
        cancel |= response.should_close();
        if confirm || cancel {
            let targets = self.vault_confirm_delete.take().unwrap();
            if confirm && !cancel { self.delete_vault_files(&targets); }
        }
    }

    fn search_panel(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let r = ui.add(TextEdit::singleline(&mut self.search).hint_text("Search all worksheets…").desired_width(f32::INFINITY));
        if self.search.is_empty() {
            r.request_focus();
        }
        ui.add_space(6.0);
        let q = self.search.trim().to_lowercase();
        if q.is_empty() {
            ui.label(RichText::new("Type to find text and formulas in every worksheet.").color(th.muted).size(12.5));
            return;
        }
        let mut open = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut total = 0;
            for f in &self.files {
                let sheet = match self.docs.iter().find(|d| &d.rel == f) {
                    Some(d) => d.sheet.clone(),
                    None => match vault::load(&self.vault.join(f)) {
                        Ok(s) => s,
                        Err(_) => continue,
                    },
                };
                let title = vault::title_of(f);
                let mut hits: Vec<(String, f32)> = vec![];
                for r in &sheet.regions {
                    let text = if r.kind == Kind::Plot { r.plot.clone().unwrap_or_default().ys } else { r.text.clone() };
                    for line in text.lines() {
                        if line.to_lowercase().contains(&q) {
                            hits.push((line.trim_start_matches('#').trim().to_string(), r.y));
                        }
                    }
                }
                let title_hit = title.to_lowercase().contains(&q);
                if hits.is_empty() && !title_hit {
                    continue;
                }
                total += 1;
                if list_row(ui, th, 0.0, &format!("{title}  ({})", hits.len()), false, false).clicked() {
                    open = Some((f.clone(), None));
                }
                for (h, y) in hits.iter().take(6) {
                    let short: String = h.chars().take(48).collect();
                    if list_row(ui, th, 14.0, &short, false, true).clicked() {
                        open = Some((f.clone(), Some(*y)));
                    }
                }
            }
            if total == 0 {
                ui.label(RichText::new("No matches.").color(th.muted));
            }
        });
        if let Some((f, y)) = open {
            self.open(&f);
            if let (Some(y), Some(d)) = (y, self.doc()) {
                d.scroll_to = Some((y - 40.0).max(0.0));
            }
        }
    }

    fn right_panel(&mut self, ui: &mut egui::Ui, th: &Theme) {
        ui.horizontal(|ui| {
            for (tab, glyph, tip) in [(RightTab::Palette, "∑", "Math palette"), (RightTab::Variables, "𝑥", "Variables"), (RightTab::Outline, "☰", "Outline")] {
                let g = if tab == RightTab::Variables { "x=" } else { glyph };
                if icon_button(ui, th, g, tip, self.right_tab == tab).clicked() {
                    self.right_tab = tab;
                }
            }
        });
        ui.add_space(4.0);
        ui.painter().line_segment([pos2(ui.min_rect().min.x, ui.cursor().min.y), pos2(ui.max_rect().max.x, ui.cursor().min.y)], Stroke::new(1.0, th.border));
        ui.add_space(6.0);
        if ui.button(RichText::new("f(x) All Functions…").strong().color(th.accent))
            .on_hover_text("Ctrl+E")
            .clicked()
        {
            self.run(Cmd::InsertFunction, &ui.ctx().clone());
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.right_tab {
            RightTab::Palette => self.palette_panel(ui, th),
            RightTab::Variables => self.variables_panel(ui, th),
            RightTab::Outline => self.outline_panel(ui, th),
        });
    }

    fn palette_panel(&mut self, ui: &mut egui::Ui, th: &Theme) {
        ui.add(egui::Label::new(RichText::new(
            "Click a button to insert it where you're typing, or at the red cross.",
        ).size(12.0).color(th.muted)).wrap());
        ui.add_space(4.0);
        for (group, items) in PALETTE {
            egui::CollapsingHeader::new(RichText::new(*group).strong().size(13.0)).default_open(*group != "Greek" && *group != "Matrix").show(ui, |ui| {
                if let Some(insertion) = palette_buttons(ui, th, items) {
                    self.pending_insert = Some(insertion.to_owned());
                }
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Insert").strong().size(13.0));
        ui.horizontal_wrapped(|ui| {
            let ctx = ui.ctx().clone();
            if ui.button("∑  Math").clicked() {
                self.run(Cmd::InsertMath, &ctx);
            }
            if ui.button("[ ]  Matrix").on_hover_text("Insert Matrix (Ctrl+M)").clicked() {
                self.run(Cmd::InsertMatrix, &ctx);
            }
            if ui.button("T  Text").clicked() {
                self.run(Cmd::InsertText, &ctx);
            }
            if ui.button("Image…").clicked() {
                self.run(Cmd::InsertImage, &ctx);
            }
            if ui.button("📈  Graph").on_hover_text("Insert X-Y Graph (@ or Ctrl+2)").clicked() {
                self.run(Cmd::InsertPlot, &ctx);
            }
            if ui.button("3D  Graph").on_hover_text("Insert 3D Surface Plot").clicked() {
                self.run(Cmd::InsertPlot3d, &ctx);
            }
            for (label, cmd) in [
                ("Polar", Cmd::InsertPolarPlot),
                ("Contour", Cmd::InsertContourPlot),
                ("Vector field", Cmd::InsertVectorFieldPlot),
            ] {
                if ui.button(label).clicked() {
                    self.run(cmd, &ctx);
                }
            }
        });
        ui.add_space(8.0);
        egui::CollapsingHeader::new(RichText::new("Mathcad 15 Shortcuts").strong().size(13.0))
            .default_open(false)
            .show(ui, |ui| {
                for (k, d) in [
                    (":", "Define  :="),
                    ("=", "Evaluate  ="),
                    ("/", "Fraction"),
                    ("^", "Power"),
                    ("\\", "Square root"),
                    ("Ctrl+\\", "n-th root"),
                    ("Ctrl+M", "Insert Matrix"),
                    ("Ctrl+G", "Toggle Greek letter"),
                    ("Ctrl+I", "Indefinite integral"),
                    ("Ctrl+.", "Symbolic evaluation →"),
                    ("Ctrl+Shift+4 / 3", "Σ / Π with limits"),
                    ("Ctrl+Shift+P / Z", "π / ∞"),
                    ("]", "Add program line"),
                    ("{  /  }", "Local ← / if branch"),
                    ("Ctrl+Shift+]", "otherwise branch"),
                    ("Ctrl+Shift+' / Ctrl+]", "for / while loop"),
                    ("Ctrl+Shift+\\", "return value"),
                    ("Space", "Expand selection (or → Text)"),
                    ("Tab", "Next placeholder / exit"),
                    ("\"", "Start Text region"),
                    ("@", "Start X-Y Plot region"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(k).monospace().size(11.5).color(th.accent));
                        ui.label(RichText::new(d).size(11.5).color(th.muted));
                    });
                }
            });
    }

    fn variables_panel(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        if d.calc.vars.is_empty() {
            ui.label(RichText::new("Nothing defined yet. Type  x := 5  on the page.").color(th.muted).size(12.5));
        } else {
            ui.label(RichText::new(format!("{} definitions, in calculation order", d.calc.vars.len())).size(12.0).color(th.muted));
            ui.add_space(4.0);
        }
        for (name, val) in &d.calc.vars {
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
            let p = ui.painter().with_clip_rect(rect);
            p.text(pos2(rect.min.x + 4.0, rect.center().y), Align2::LEFT_CENTER, crate::math::greek(name), FontId::proportional(14.0), th.math.var);
            p.text(pos2(rect.max.x - 4.0, rect.center().y), Align2::RIGHT_CENTER, val, FontId::proportional(13.0), if val == "function" { th.math.func } else { th.math.result });
        }
        if !d.calc.trace_log.is_empty() {
            ui.separator();
            let mut clear = false;
            egui::CollapsingHeader::new(format!("Trace / Debug ({})", d.calc.trace_log.len()))
                .default_open(true)
                .show(ui, |ui| {
                    clear = ui.button("Clear trace").clicked();
                    for (label, value) in &d.calc.trace_log {
                        ui.label(RichText::new(label).strong().color(th.text));
                        ui.label(RichText::new(value).monospace().color(th.math.result));
                    }
                });
            if clear { d.calc.trace_log.clear(); }
        }
    }

    fn outline_panel(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let mut heads: Vec<(usize, String, f32)> = vec![];
        for r in d.sheet.ordered_regions() {
            if r.kind == Kind::Text {
                for line in r.text.lines() {
                    if let Some((level, title)) = crate::model::text_heading(line) {
                        heads.push((usize::from(level - 1), title.to_string(), r.y));
                    }
                }
            }
        }
        if heads.is_empty() {
            ui.label(RichText::new("Text that starts with # becomes a heading here.").color(th.muted).size(12.5));
        }
        let mut go = None;
        for (lvl, h, y) in heads {
            if list_row(ui, th, lvl as f32 * 14.0, &h, false, lvl > 0).clicked() {
                go = Some(y);
            }
        }
        if let Some(y) = go {
            d.scroll_to = Some((y - 20.0).max(0.0));
        }
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, th.tabbar);
        ui.painter().line_segment([pos2(bar.min.x, bar.max.y - 0.5), pos2(bar.max.x, bar.max.y - 0.5)], Stroke::new(1.0, th.border));
        let mut x = bar.min.x + 8.0;
        let mut activate = None;
        let mut close = None;
        let mut split_tab = None;
        for (i, d) in self.docs.iter().enumerate() {
            let w = 190.0f32.min((bar.width() - 60.0) / self.docs.len().max(1) as f32).max(90.0);
            let r = Rect::from_min_size(pos2(x, bar.min.y + 6.0), vec2(w, 32.0));
            let resp = ui.interact(r, Id::unique(("tab", i)), Sense::click());
            let active = i == self.active;
            let in_other_pane = !active && self.split_panes.contains(&i);
            if active {
                ui.painter().rect(r, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, th.page, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
                ui.painter().line_segment([pos2(r.min.x + 1.0, r.max.y - 0.5), pos2(r.max.x - 1.0, r.max.y - 0.5)], Stroke::new(2.0, th.page));
            } else if resp.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(2.0, 3.0)), 6.0, th.hover);
            }
            let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.max.x - 26.0, r.max.y)));
            let title = if in_other_pane { format!("• {}", d.title()) } else { d.title() };
            clip.text(pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(13.0), if active || in_other_pane { th.text } else { th.muted });
            let cr = Rect::from_center_size(pos2(r.max.x - 14.0, r.center().y), vec2(18.0, 18.0));
            let cresp = ui.interact(cr, Id::unique(("tabclose", i)), Sense::click());
            if cresp.hovered() {
                ui.painter().rect_filled(cr, 4.0, th.hover);
            }
            if active || resp.hovered() || cresp.hovered() {
                ui.painter().text(cr.center(), Align2::CENTER_CENTER, "×", FontId::proportional(14.0), th.muted);
            }
            if cresp.clicked() {
                close = Some(i);
            } else if resp.clicked() || resp.middle_clicked() {
                if resp.middle_clicked() { close = Some(i) } else { activate = Some(i) }
            }
            resp.context_menu(|ui| {
                if ui.button("Open in split pane").clicked() {
                    split_tab = Some(i);
                    ui.close();
                }
                if ui.button("Close tab").clicked() {
                    close = Some(i);
                    ui.close();
                }
            });
            x += w + 2.0;
        }
        let plus = Rect::from_min_size(pos2(x + 4.0, bar.min.y + 9.0), vec2(24.0, 24.0));
        let presp = ui.interact(plus, Id::unique("tab_plus"), Sense::click()).on_hover_text("New worksheet");
        if presp.hovered() {
            ui.painter().rect_filled(plus, 5.0, th.hover);
        }
        ui.painter().text(plus.center(), Align2::CENTER_CENTER, "+", FontId::proportional(17.0), th.muted);
        if presp.clicked() {
            let ctx = ui.ctx().clone();
            self.run(Cmd::NewSheet, &ctx);
        }
        if let Some(i) = activate {
            self.activate_doc(i);
        }
        if let Some(i) = split_tab {
            self.split_right(Some(i));
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
    }

    fn view_header(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let ctx = ui.ctx().clone();
        let Some(d) = self.docs.get(self.active) else { return };
        let folder = d.rel.parent().map(|p| p.to_string_lossy().replace('\\', " / ")).unwrap_or_default();
        let title = d.title();
        let dec = d.sheet.decimals;
        let preview = d.view_mode == crate::sheet_view::ViewMode::WordPreview;
        let mut cmd = None;
        Frame::new().inner_margin(Margin { left: 14, right: 10, top: 6, bottom: 6 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                if !folder.is_empty() {
                    ui.label(RichText::new(format!("{folder} /")).color(th.muted).size(13.5));
                }
                let r = ui.add(egui::Label::new(RichText::new(&title).color(th.text).size(13.5)).sense(Sense::click())).on_hover_text("Click to rename");
                if r.clicked() {
                    cmd = Some(Cmd::RenameSheet);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button(RichText::new("⋯").size(16.0), |ui| {
                        for (label, c) in [
                            ("Split workspace right", Cmd::SplitRight),
                            ("Copy as text", Cmd::CopyText),
                            ("Import .xmcd / .mcdx / .sm…", Cmd::ImportXmcd),
                            ("Export worksheet…", Cmd::ExportXmcd),
                            ("Separate overlapping regions", Cmd::SeparateRegions),
                            ("Recalculate", Cmd::Recalculate),
                            ("Rename…", Cmd::RenameSheet),
                            ("Delete worksheet", Cmd::DeleteSheet),
                        ] {
                            if ui.button(label).clicked() {
                                cmd = Some(c);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Insert", |ui| {
                        for (label, action) in [("Math", Cmd::InsertMath), ("Text", Cmd::InsertText),
                            ("Graph", Cmd::InsertPlot), ("Image…", Cmd::InsertImage)] {
                            if ui.button(label).clicked() { cmd = Some(action); ui.close(); }
                        }
                    });
                    if ui.add(egui::Button::selectable(preview, "📄 Word Preview")).on_hover_text("Ctrl+Shift+P").clicked() {
                        cmd = Some(Cmd::ToggleWordPreview);
                    }
                    if small_icon(ui, th, "◫", "Split workspace right (2+ tabs side by side)").clicked() {
                        cmd = Some(Cmd::SplitRight);
                    }
                    ui.menu_button(RichText::new(format!("0.{}", "0".repeat(dec.max(1)))).size(12.5).color(th.muted), |ui| {
                        if ui.button("More decimals").clicked() {
                            cmd = Some(Cmd::MoreDecimals);
                        }
                        if ui.button("Fewer decimals").clicked() {
                            cmd = Some(Cmd::FewerDecimals);
                        }
                    })
                    .response
                    .on_hover_text("Decimal places in results");
                    ui.add_space(6.0);
                    if small_icon(ui, th, "📈", "Insert graph (@)").clicked() {
                        cmd = Some(Cmd::InsertPlot);
                    }
                    if small_icon(ui, th, "3D", "Insert 3D surface plot").clicked() {
                        cmd = Some(Cmd::InsertPlot3d);
                    }
                    if small_icon(ui, th, "[ ]", "Insert matrix (Ctrl+M)").clicked() {
                        cmd = Some(Cmd::InsertMatrix);
                    }
                    if small_icon(ui, th, "T", "Insert text (\")").clicked() {
                        cmd = Some(Cmd::InsertText);
                    }
                    if small_icon(ui, th, "∑", "Insert math").clicked() {
                        cmd = Some(Cmd::InsertMath);
                    }
                    if ui.button(RichText::new("f(x)").strong().color(th.accent))
                        .on_hover_text("Вставка функции (Ctrl+E)")
                        .clicked()
                    {
                        cmd = Some(Cmd::InsertFunction);
                    }
                    if small_icon(ui, th, "⇕", "Separate overlapping regions").clicked() {
                        cmd = Some(Cmd::SeparateRegions);
                    }
                    ui.add_space(6.0);
                    if small_icon(ui, th, "↷", "Redo (Ctrl+Y)").clicked() {
                        cmd = Some(Cmd::Redo);
                    }
                    if small_icon(ui, th, "↶", "Undo (Ctrl+Z)").clicked() {
                        cmd = Some(Cmd::Undo);
                    }
                });
            });
        });
        if let Some(c) = cmd {
            self.run(c, &ctx);
        }
    }

    fn empty_state(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let ctx = ui.ctx().clone();
        ui.add_space(ui.available_height() * 0.3);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("No worksheet is open").size(20.0).color(th.muted));
            ui.add_space(10.0);
            if ui.link(RichText::new("Create new worksheet (Ctrl+N)").color(th.accent)).clicked() {
                self.run(Cmd::NewSheet, &ctx);
            }
            if ui.link(RichText::new("Go to worksheet (Ctrl+O)").color(th.accent)).clicked() {
                self.run(Cmd::QuickOpen, &ctx);
            }
        });
    }

    fn command_palette(&mut self, ctx: &egui::Context, th: &Theme) {
        let q = self.cmd_query.to_lowercase();
        let matches = |s: &str| q.split_whitespace().all(|w| s.to_lowercase().contains(w));
        // Items: (label, hint, action)
        let items: Vec<(String, String, Result<Cmd, PathBuf>)> = if self.cmd_files {
            self.files
                .iter()
                .filter(|f| matches(&f.to_string_lossy()))
                .map(|f| (vault::title_of(f), f.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(), Err(f.clone())))
                .collect()
        } else {
            COMMANDS.iter().filter(|c| matches(c.0)).map(|c| (c.0.to_string(), c.1.to_string(), Ok(c.2))).collect()
        };
        let mut chosen = None;
        let mut close = false;
        let modal = egui::Modal::new(Id::unique("command_palette"))
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10).inner_margin(10))
            .show(ctx, |ui| {
                ui.set_width(560.0);
                let hint = if self.cmd_files { "Find a worksheet…" } else { "Type a command…" };
                let r = ui.add(TextEdit::singleline(&mut self.cmd_query).hint_text(hint).desired_width(f32::INFINITY).font(FontId::proportional(16.0)).margin(vec2(8.0, 6.0)));
                r.request_focus();
                if r.changed() {
                    self.cmd_index = 0;
                }
                ui.add_space(6.0);
                if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                    self.cmd_index = (self.cmd_index + 1).min(items.len().saturating_sub(1));
                }
                if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                    self.cmd_index = self.cmd_index.saturating_sub(1);
                }
                for (i, (label, hint, act)) in items.iter().take(12).enumerate() {
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                    if resp.hovered() {
                        self.cmd_index = i;
                    }
                    if i == self.cmd_index {
                        ui.painter().rect_filled(rect, 6.0, th.hover);
                    }
                    ui.painter().text(pos2(rect.min.x + 10.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), th.text);
                    ui.painter().text(pos2(rect.max.x - 10.0, rect.center().y), Align2::RIGHT_CENTER, hint, FontId::proportional(12.0), th.muted);
                    if resp.clicked() {
                        chosen = Some(act.clone());
                    }
                }
                if items.is_empty() {
                    ui.label(RichText::new("No matches").color(th.muted));
                }
                ui.add_space(4.0);
                ui.label(RichText::new("↑↓ to move   ↵ to choose   esc to close").size(11.5).color(th.faint));
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    if let Some(it) = items.get(self.cmd_index) {
                        chosen = Some(it.2.clone());
                    }
                }
            });
        if modal.should_close() {
            close = true;
        }
        if let Some(c) = chosen {
            self.cmd_open = false;
            match c {
                Ok(cmd) => self.run(cmd, ctx),
                Err(f) => self.open(&f),
            }
        } else if close {
            self.cmd_open = false;
        }
    }

    fn rename_dialog(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some((rel, mut name)) = self.rename.clone() else { return };
        let mut done = None;
        let modal = egui::Modal::new(Id::unique("rename"))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new("Rename worksheet").strong());
                ui.add_space(6.0);
                let r = ui.add(TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
                r.request_focus();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
        if modal.should_close() {
            done = Some(false);
        }
        match done {
            Some(true) => {
                self.rename = None;
                self.rename_file(&rel, &name);
            }
            Some(false) => self.rename = None,
            None => self.rename = Some((rel, name)),
        }
    }

    fn matrix_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some((mut rows_s, mut cols_s, just_opened)) = self.matrix_dialog.clone() else { return };
        let mut done: Option<bool> = None;
        let modal = egui::Modal::new(Id::unique("matrix_dialog"))
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width(280.0);
                ui.label(RichText::new("Insert Matrix").strong().size(15.0));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Rows:");
                    let rr = ui.add(TextEdit::singleline(&mut rows_s).desired_width(60.0));
                    if just_opened {
                        rr.request_focus();
                    }
                    ui.add_space(10.0);
                    ui.label("Columns:");
                    ui.add(TextEdit::singleline(&mut cols_s).desired_width(60.0));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Presets:").size(12.0).color(th.muted));
                    for (r, c) in [(2, 2), (3, 3), (3, 1), (1, 3)] {
                        if ui.small_button(format!("{r}×{c}")).clicked() {
                            rows_s = r.to_string();
                            cols_s = c.to_string();
                            done = Some(true);
                        }
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Insert").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
        if modal.should_close() {
            done = Some(false);
        }
        match done {
            Some(true) => {
                let rows = rows_s.trim().parse::<usize>().unwrap_or(2).clamp(1, 20);
                let cols = cols_s.trim().parse::<usize>().unwrap_or(2).clamp(1, 20);
                self.matrix_dialog = None;
                self.apply_insert_matrix(rows, cols);
            }
            Some(false) => self.matrix_dialog = None,
            None => self.matrix_dialog = Some((rows_s, cols_s, false)),
        }
    }

    fn function_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let just_opened = std::mem::take(&mut self.func_dialog_focus);
        let search_id = Id::unique("function_catalog_search");
        let can_insert = self.docs.get(self.active).is_some();
        let mut chosen = None;
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("function_catalog"))
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10).inner_margin(14))
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 48.0).clamp(280.0, 640.0);
                let list_height = (ctx.content_rect().height() - 240.0).clamp(100.0, 260.0);
                ui.set_width(width);
                ui.label(RichText::new("Вставка функции — f(x)").strong().size(17.0));
                ui.add_space(6.0);

                // Consume list navigation before the search field handles the same keys.
                let (up, down, enter) = if just_opened {
                    (false, false, false)
                } else {
                    ui.input_mut(|input| {
                        let modifiers = egui::Modifiers::NONE;
                        (
                            input.consume_key(modifiers, Key::ArrowUp),
                            input.consume_key(modifiers, Key::ArrowDown),
                            input.consume_key(modifiers, Key::Enter),
                        )
                    })
                };
                let search = ui.add(TextEdit::singleline(&mut self.func_search)
                    .id(search_id)
                    .hint_text("Поиск по имени или описанию…")
                    .desired_width(f32::INFINITY));
                if just_opened {
                    search.request_focus();
                }
                let mut scroll_to_selection = search.changed() || up || down || just_opened;
                if search.changed() {
                    self.func_selected = 0;
                }

                ui.add_space(6.0);
                let query = self.func_search.to_lowercase();
                let columns_size = vec2(width, list_height);
                let columns_layout = Layout::left_to_right(Align::Min);
                let selected = ui.allocate_ui_with_layout(columns_size, columns_layout, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width((width * 0.34).min(205.0));
                        egui::ScrollArea::vertical().id_salt("categories")
                            .max_height(list_height).auto_shrink([false, false])
                            .show(ui, |ui| {
                                for category in std::iter::once("All").chain(CATEGORIES.iter().copied()) {
                                    let (label, count) = if category == "All" {
                                        ("Все", FUNCTIONS.len())
                                    } else {
                                        (category, FUNCTIONS.iter().filter(|doc| doc.category == category).count())
                                    };
                                    let label = format!("{label} ({count})");
                                    if list_row(ui, th, 0.0, &label, self.func_category == category, false)
                                        .on_hover_text(&label)
                                        .clicked()
                                    {
                                        self.func_category = category.into();
                                        self.func_selected = 0;
                                        scroll_to_selection = true;
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let matches: Vec<_> = FUNCTIONS.iter().filter(|doc| {
                            (self.func_category == "All" || self.func_category == doc.category)
                                && query.split_whitespace().all(|word| {
                                    doc.name.to_lowercase().contains(word)
                                        || doc.description.to_lowercase().contains(word)
                                })
                        }).collect();
                        let last = matches.len().saturating_sub(1);
                        self.func_selected = self.func_selected.min(last);
                        if up {
                            self.func_selected = self.func_selected.saturating_sub(1);
                        } else if down {
                            self.func_selected = (self.func_selected + 1).min(last);
                        }

                        egui::ScrollArea::vertical().id_salt("functions")
                            .max_height(list_height).auto_shrink([false, false])
                            .show(ui, |ui| {
                                if matches.is_empty() {
                                    ui.label(RichText::new("Функции не найдены").color(th.muted));
                                }
                                for (index, doc) in matches.iter().enumerate() {
                                    let selected = self.func_selected == index;
                                    let arguments = doc.signature.strip_prefix(doc.name).unwrap_or(doc.signature);
                                    let row = egui::Button::selectable(selected, RichText::new(doc.name).strong())
                                        .right_text(RichText::new(arguments).monospace().color(th.muted))
                                        .truncate();
                                    let response = ui.add_sized([ui.available_width(), 26.0], row)
                                        .on_hover_text(doc.signature);
                                    if selected && scroll_to_selection {
                                        response.scroll_to_me(None);
                                    }
                                    if response.clicked() {
                                        self.func_selected = index;
                                    }
                                    if can_insert && response.double_clicked() {
                                        chosen = Some(doc.insert);
                                    }
                                }
                            });
                        matches.get(self.func_selected).copied()
                    }).inner
                }).inner;
                if let Some(doc) = selected {
                    ui.add_space(6.0);
                    Frame::new().fill(th.page).stroke(Stroke::new(1.0, th.border))
                        .corner_radius(6).inner_margin(10).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(doc.signature).monospace().strong().color(th.accent));
                            ui.label(doc.description);
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new("Пример:").color(th.muted));
                                ui.label(RichText::new(doc.example).monospace());
                            });
                        });
                    if can_insert && enter {
                        chosen = Some(doc.insert);
                    }
                }

                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button("Отмена").clicked();
                    if ui.add_enabled(can_insert && selected.is_some(), egui::Button::new("Вставить")).clicked() {
                        chosen = selected.map(|doc| doc.insert);
                    }
                });
            });

        let close_without_insert = modal.should_close() || cancel;
        if close_without_insert || chosen.is_some() {
            self.func_dialog = false;
            ctx.memory_mut(|memory| memory.surrender_focus(search_id));
            if let Some(doc) = self.doc() {
                if let Some(insert) = chosen.filter(|_| !close_without_insert) {
                    doc.prepare_function_insert();
                    self.pending_insert = Some(insert.into());
                } else {
                    doc.focus_edit = doc.editing.is_some();
                }
            }
            ctx.request_repaint();
        }
    }

    fn export_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let mut action: Option<bool> = None;
        let modal = egui::Modal::new(Id::unique("export_xmcd_dialog"))
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new("Export worksheet").strong().size(15.0));
                ui.add_space(10.0);
                for format in [ExportFormat::Xmcd, ExportFormat::Docx, ExportFormat::Pdf] {
                    ui.radio_value(&mut self.export_format, format, format.label());
                }
                ui.add_space(6.0);
                match self.export_format {
                    ExportFormat::Xmcd => {
                        ui.checkbox(&mut self.export_split_range_eval, "Split a[i] := expr = into separate a[i] = table");
                    }
                    ExportFormat::Docx => {
                        ui.checkbox(&mut self.export_gost_style, "ГОСТ 7.32 formatting (Times New Roman 14pt, 1.5×)");
                        ui.checkbox(&mut self.export_include_plots, "Embed rendered plots");
                    }
                    ExportFormat::Pdf => {
                        ui.checkbox(&mut self.export_include_plots, "Embed rendered plots");
                    }
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Export…").clicked() {
                        action = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        action = Some(false);
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    action = Some(true);
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    action = Some(false);
                }
            });
        if modal.should_close() {
            action = Some(false);
        }
        match action {
            Some(true) => {
                self.export_dialog = false;
                if let Some(title) = self.docs.get(self.active).map(|d| d.title()) {
                    let ext = self.export_format.extension();
                    if let Some(mut path) = rfd::FileDialog::new()
                        .set_title("Export worksheet")
                        .set_directory(&self.vault)
                        .set_file_name(format!("{title}.{ext}"))
                        .add_filter(self.export_format.label(), &[ext])
                        .save_file()
                    {
                        if path.extension().is_none() {
                            path.set_extension(ext);
                        }
                        self.export_file(&path);
                    }
                }
            }
            Some(false) => self.export_dialog = false,
            None => {}
        }
    }

    fn vault_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let mut switch_to: Option<(PathBuf, bool)> = None;
        let mut remove_path: Option<PathBuf> = None;
        let mut pick_open_folder = false;
        let mut pick_create_parent = false;
        let mut close = false;

        let modal = egui::Modal::new(Id::unique("vault_switcher_dialog"))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10.0).inner_margin(16.0))
            .show(ctx, |ui| {
                ui.set_width(600.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Manage vaults").strong().size(16.0).color(th.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_icon(ui, th, "✕", "Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                ui.columns(2, |cols| {
                    // Left column: recent vaults (Obsidian-style).
                    let ui = &mut cols[0];
                    ui.label(RichText::new("Your vaults").strong().size(13.0).color(th.muted));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        let recent = self.vault_registry.recent.clone();
                        let can_remove = recent.len() > 1;
                        for path in recent {
                            let is_active = vault::same_vault_path(&self.vault, &path);
                            let exists = path.is_dir();
                            let total_w = ui.available_width().max(120.0);
                            let btn_w = if can_remove { 26.0 } else { 0.0 };
                            let row_w = (total_w - btn_w).max(80.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 44.0), Sense::click());
                                let bg = if is_active {
                                    th.accent_soft
                                } else if resp.hovered() {
                                    th.hover
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(rect, 6.0, bg);
                                if is_active {
                                    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, th.accent), egui::StrokeKind::Inside);
                                }
                                let clip = ui.painter().with_clip_rect(rect.shrink2(vec2(6.0, 2.0)));
                                let name = vault::vault_name(&path);
                                let title = if is_active { format!("● {name}") } else { name };
                                clip.text(
                                    pos2(rect.left() + 8.0, rect.top() + 14.0),
                                    Align2::LEFT_CENTER,
                                    title,
                                    FontId::proportional(13.5),
                                    if exists { th.text } else { th.muted },
                                );
                                let sub = if exists {
                                    path.display().to_string()
                                } else {
                                    format!("{} (missing)", path.display())
                                };
                                clip.text(
                                    pos2(rect.left() + 8.0, rect.top() + 31.0),
                                    Align2::LEFT_CENTER,
                                    sub,
                                    FontId::proportional(11.0),
                                    th.muted,
                                );
                                if resp.on_hover_text(path.display().to_string()).clicked() {
                                    switch_to = Some((path.clone(), false));
                                }

                                if can_remove {
                                    let (del_rect, del_resp) = ui.allocate_exact_size(vec2(24.0, 44.0), Sense::click());
                                    if del_resp.hovered() {
                                        ui.painter().rect_filled(del_rect, 6.0, th.hover);
                                    }
                                    ui.painter().text(
                                        del_rect.center(),
                                        Align2::CENTER_CENTER,
                                        "✕",
                                        FontId::proportional(13.0),
                                        if del_resp.hovered() { th.error } else { th.muted },
                                    );
                                    if del_resp.on_hover_text("Remove from list (files are kept)").clicked() {
                                        remove_path = Some(path.clone());
                                    }
                                }
                            });
                            ui.add_space(3.0);
                        }
                    });

                    // Right column: Open existing folder / Create new vault.
                    let ui = &mut cols[1];
                    Frame::new()
                        .fill(th.page)
                        .stroke(Stroke::new(1.0, th.border))
                        .corner_radius(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("Open folder as vault").strong().size(13.5).color(th.text));
                            ui.label(RichText::new("Choose any existing folder with .calc, .xmcd, .mcdx or .sm files.").size(11.5).color(th.muted));
                            ui.add_space(6.0);
                            if ui.button("Open…").clicked() {
                                pick_open_folder = true;
                            }
                        });

                    ui.add_space(10.0);

                    Frame::new()
                        .fill(th.page)
                        .stroke(Stroke::new(1.0, th.border))
                        .corner_radius(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("Create new vault").strong().size(13.5).color(th.text));
                            ui.add_space(4.0);
                            ui.label(RichText::new("Vault name").size(11.5).color(th.muted));
                            ui.add(
                                TextEdit::singleline(&mut self.new_vault_name)
                                    .hint_text("My Engineering Vault")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(6.0);
                            ui.label(RichText::new("Location").size(11.5).color(th.muted));
                            ui.horizontal(|ui| {
                                let loc = self.new_vault_parent.display().to_string();
                                ui.add(
                                    egui::Label::new(RichText::new(loc).size(11.5).color(th.text))
                                        .truncate(),
                                );
                                if ui.button("Browse…").clicked() {
                                    pick_create_parent = true;
                                }
                            });
                            ui.add_space(4.0);
                            ui.checkbox(&mut self.new_vault_seed, "Add sample worksheets");
                            ui.add_space(6.0);
                            let trimmed = self.new_vault_name.trim().to_string();
                            let can_create = !trimmed.is_empty()
                                && !trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
                            if ui.add_enabled(can_create, egui::Button::new("Create")).clicked() {
                                let target = self.new_vault_parent.join(&trimmed);
                                switch_to = Some((target, self.new_vault_seed));
                                self.new_vault_name.clear();
                            }
                        });
                });

                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });

        if modal.should_close() || close {
            self.vault_dialog = false;
        }
        if let Some(p) = remove_path {
            self.remove_recent_vault(&p);
        }
        if pick_open_folder {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Open folder as CalcNote vault")
                .set_directory(&self.new_vault_parent)
                .pick_folder()
            {
                switch_to = Some((folder, false));
            }
        }
        if pick_create_parent {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Choose location for new vault")
                .set_directory(&self.new_vault_parent)
                .pick_folder()
            {
                self.new_vault_parent = folder;
            }
        }
        if let Some((target, seed)) = switch_to {
            self.switch_vault(target, seed);
        }
    }

    fn update_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        use crate::updater::{self, UpdateState};
        let state = self.update_state.lock().map(|g| g.clone()).unwrap_or_default();
        let mut close = false;
        let mut start_download: Option<updater::ReleaseInfo> = None;
        let mut recheck = false;
        let mut open_url: Option<String> = None;
        let mut install_dir: Option<PathBuf> = None;

        let modal = egui::Modal::new(Id::unique("update_dialog"))
            .frame(Frame::new().fill(th.side).stroke(Stroke::new(1.0, th.border)).corner_radius(10.0).inner_margin(16.0))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("CalcNote Updates").strong().size(16.0).color(th.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_icon(ui, th, "✕", "Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.label(RichText::new(format!("Current version: v{}", updater::CURRENT_VERSION)).size(12.0).color(th.muted));
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                match &state {
                    UpdateState::Idle | UpdateState::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Checking GitHub releases…").color(th.text));
                        });
                    }
                    UpdateState::UpToDate(tag) => {
                        ui.label(RichText::new(format!("✓ You are up to date (latest: {tag}).")).color(Color32::from_rgb(0x44, 0xb3, 0x7a)));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Check again").clicked() {
                                recheck = true;
                            }
                            if ui.button("Open GitHub Releases").clicked() {
                                open_url = Some(format!("https://github.com/{}/releases", updater::REPO));
                            }
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    }
                    UpdateState::Available(info) => {
                        ui.label(RichText::new(format!("New version {} is available!", info.tag)).strong().size(14.0).color(th.accent));
                        if let Some(name) = &info.asset_name {
                            let sz = info.asset_size.map(|b| format!(" ({})", updater::format_size(b))).unwrap_or_default();
                            ui.label(RichText::new(format!("Package: {name}{sz}")).size(12.0).color(th.muted));
                        }
                        if !info.body.trim().is_empty() {
                            ui.add_space(6.0);
                            Frame::new().fill(th.page).stroke(Stroke::new(1.0, th.border)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                                    ui.label(RichText::new(&info.body).size(12.0).color(th.text));
                                });
                            });
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if info.download_url.is_some() && ui.button("Download from GitHub").clicked() {
                                start_download = Some(info.clone());
                            }
                            if ui.button("Open on GitHub").clicked() {
                                open_url = Some(info.html_url.clone());
                            }
                            if ui.button("Later").clicked() {
                                close = true;
                            }
                        });
                    }
                    UpdateState::Downloading(info) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            let name = info.asset_name.as_deref().unwrap_or(&info.tag);
                            ui.label(RichText::new(format!("Downloading {name}…")).color(th.text));
                        });
                    }
                    UpdateState::Downloaded { info, archive_path, extracted_dir } => {
                        ui.label(RichText::new(format!("✓ Downloaded {}!", info.tag)).strong().color(Color32::from_rgb(0x44, 0xb3, 0x7a)));
                        ui.label(RichText::new(format!("Saved to: {}", archive_path.display())).size(11.5).color(th.muted));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            #[cfg(target_os = "windows")]
                            if let Some(dir) = extracted_dir {
                                if ui.button("Install & Restart").clicked() {
                                    install_dir = Some(dir.clone());
                                }
                            }
                            let _ = extracted_dir;
                            if let Some(parent) = archive_path.parent() {
                                if ui.button("Open folder").clicked() {
                                    open_url = Some(parent.to_string_lossy().to_string());
                                }
                            }
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    }
                    UpdateState::Error(err) => {
                        ui.label(RichText::new(format!("Update check failed: {err}")).color(th.error));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Retry").clicked() {
                                recheck = true;
                            }
                            if ui.button("Open GitHub Releases").clicked() {
                                open_url = Some(format!("https://github.com/{}/releases", updater::REPO));
                            }
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    }
                }

                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });

        if modal.should_close() || close {
            self.update_dialog = false;
        }
        if recheck {
            updater::spawn_check(self.update_state.clone(), ctx.clone());
        }
        if let Some(info) = start_download {
            updater::spawn_download(info, self.update_state.clone(), ctx.clone());
        }
        if let Some(target) = open_url {
            updater::open_external(&target);
        }
        #[cfg(target_os = "windows")]
        if let Some(dir) = install_dir {
            // Save dirty docs before restarting.
            for i in 0..self.docs.len() {
                if self.docs[i].needs_save {
                    self.save_doc(i);
                }
            }
            match updater::install_and_restart_windows(&dir) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.notify(format!("Update install failed: {e}")),
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = install_dir;
    }
}
