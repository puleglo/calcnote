//! Colours and egui styling for the dark and light looks.

use crate::render::Palette;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub page: Color32,
    pub side: Color32,
    pub tabbar: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub error: Color32,
    pub dots: Color32,
    pub plot_bg: Color32,
    pub grid: Color32,
    pub axis: Color32,
    pub math: MathColors,
}

#[derive(Clone)]
pub struct MathColors {
    pub var: Color32,
    pub num: Color32,
    pub op: Color32,
    pub unit: Color32,
    pub func: Color32,
    pub result: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Theme {
    pub fn dark() -> Theme {
        Theme {
            dark: true,
            page: hex(0x1e1e1e),
            side: hex(0x262626),
            tabbar: hex(0x202020),
            border: hex(0x363636),
            text: hex(0xdadada),
            muted: hex(0xa3a3a3),
            faint: hex(0x6b6b6b),
            accent: hex(0x8a5cf5),
            accent_soft: Color32::from_rgba_unmultiplied(0x8a, 0x5c, 0xf5, 40),
            hover: hex(0x323232),
            error: hex(0xfb464c),
            dots: hex(0x2c2c2c),
            plot_bg: hex(0x232323),
            grid: hex(0x2f2f2f),
            axis: hex(0x5a5a5a),
            math: MathColors {
                var: hex(0xe6e6e6),
                num: hex(0xe5c07b),
                op: hex(0xa8a8a8),
                unit: hex(0x6cb6ff),
                func: hex(0xc49bff),
                result: hex(0xb9a3ff),
            },
        }
    }
    pub fn light() -> Theme {
        Theme {
            dark: false,
            page: hex(0xffffff),
            side: hex(0xf6f6f6),
            tabbar: hex(0xececec),
            border: hex(0xe0e0e0),
            text: hex(0x222222),
            muted: hex(0x5c5c5c),
            faint: hex(0xababab),
            accent: hex(0x7a4ce8),
            accent_soft: Color32::from_rgba_unmultiplied(0x7a, 0x4c, 0xe8, 30),
            hover: hex(0xe9e9e9),
            error: hex(0xe93147),
            dots: hex(0xebebeb),
            plot_bg: hex(0xfbfbfb),
            grid: hex(0xececec),
            axis: hex(0xb0b0b0),
            math: MathColors {
                var: hex(0x1d1d1d),
                num: hex(0xa35a00),
                op: hex(0x6a6a6a),
                unit: hex(0x1f6fd1),
                func: hex(0x8a3ab9),
                result: hex(0x6b3fd8),
            },
        }
    }

    pub fn palette(&self) -> Palette {
        Palette {
            var: self.math.var,
            num: self.math.num,
            op: self.math.op,
            unit: self.math.unit,
            func: self.math.func,
            result: self.math.result,
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = self.side;
        v.window_fill = self.side;
        v.window_stroke = Stroke::new(1.0, self.border);
        v.extreme_bg_color = if self.dark { hex(0x161616) } else { hex(0xffffff) };
        v.faint_bg_color = self.hover;
        v.code_bg_color = self.hover;
        v.override_text_color = Some(self.text);
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.accent.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, self.accent);
        v.window_corner_radius = CornerRadius::same(10);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        v.widgets.noninteractive.bg_fill = self.side;
        v.widgets.inactive.bg_fill = self.hover;
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.weak_bg_fill = self.hover;
        v.widgets.hovered.bg_fill = self.hover;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.weak_bg_fill = self.accent_soft;
        v.widgets.active.bg_fill = self.accent_soft;
        v.widgets.open.weak_bg_fill = self.hover;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(5);
        }
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.text_styles = [
                (TextStyle::Heading, FontId::new(20.0, FontFamily::Proportional)),
                (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
                (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
                (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
                (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
            ]
            .into();
            s.spacing.item_spacing = egui::vec2(6.0, 4.0);
            s.spacing.button_padding = egui::vec2(6.0, 3.0);
        });
    }
}
