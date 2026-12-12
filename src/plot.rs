//! Drawing X-Y graphs.

use crate::math;
use crate::model::{PlotData, PlotKind};
use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Stroke, pos2};

pub const SERIES: [Color32; 5] = [
    Color32::from_rgb(0x8a, 0x5c, 0xf5),
    Color32::from_rgb(0x2e, 0xb8, 0xa6),
    Color32::from_rgb(0xe0, 0x8a, 0x2e),
    Color32::from_rgb(0xe9, 0x4f, 0x6e),
    Color32::from_rgb(0x4a, 0x9a, 0xf0),
];

fn nice_step(span: f64, target: f64) -> f64 {
    let raw = span / target;
    if !(raw.is_finite()) || raw <= 0.0 {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let k = if n < 1.5 { 1.0 } else if n < 3.5 { 2.0 } else if n < 7.5 { 5.0 } else { 10.0 };
    k * mag
}

pub fn paint(painter: &egui::Painter, rect: Rect, data: &PlotData, xlabel: &str, th: &Theme) {
    painter.rect_filled(rect, 6.0, th.plot_bg);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
    let area = Rect::from_min_max(pos2(rect.min.x + 46.0, rect.min.y + 12.0), pos2(rect.max.x - 12.0, rect.max.y - 30.0));
    let pts: Vec<[f64; 2]> = data.series.iter().flat_map(|s| s.1.iter().copied()).filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
    if pts.is_empty() {
        let msg = data.error.clone().unwrap_or_else(|| "Nothing to plot yet".into());
        painter.text(rect.center(), Align2::CENTER_CENTER, msg, FontId::proportional(13.0), if data.error.is_some() { th.error } else { th.muted });
        return;
    }
    let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &pts {
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        y0 = y0.min(p[1]);
        y1 = y1.max(p[1]);
    }
    if (x1 - x0).abs() < 1e-300 {
        x0 -= 1.0;
        x1 += 1.0;
    }
    if (y1 - y0).abs() < 1e-300 {
        y0 -= 1.0;
        y1 += 1.0;
    }
    let pad = (y1 - y0) * 0.06;
    y0 -= pad;
    y1 += pad;
    let sx = |x: f64| area.min.x + ((x - x0) / (x1 - x0)) as f32 * area.width();
    let sy = |y: f64| area.max.y - ((y - y0) / (y1 - y0)) as f32 * area.height();

    // Grid and tick labels.
    let small = FontId::proportional(11.0);
    let xs = nice_step(x1 - x0, 6.0);
    let mut gx = (x0 / xs).ceil() * xs;
    while gx <= x1 + 1e-9 {
        let px = sx(gx);
        painter.line_segment([pos2(px, area.min.y), pos2(px, area.max.y)], Stroke::new(1.0, th.grid));
        painter.text(pos2(px, area.max.y + 4.0), Align2::CENTER_TOP, math::fmt_num_text(gx, 3), small.clone(), th.muted);
        gx += xs;
    }
    let ys = nice_step(y1 - y0, 5.0);
    let mut gy = (y0 / ys).ceil() * ys;
    while gy <= y1 + 1e-9 {
        let py = sy(gy);
        painter.line_segment([pos2(area.min.x, py), pos2(area.max.x, py)], Stroke::new(1.0, th.grid));
        painter.text(pos2(area.min.x - 5.0, py), Align2::RIGHT_CENTER, math::fmt_num_text(gy, 3), small.clone(), th.muted);
        gy += ys;
    }
    // Axes through zero, when visible.
    if x0 < 0.0 && x1 > 0.0 {
        painter.line_segment([pos2(sx(0.0), area.min.y), pos2(sx(0.0), area.max.y)], Stroke::new(1.0, th.axis));
    }
    if y0 < 0.0 && y1 > 0.0 {
        painter.line_segment([pos2(area.min.x, sy(0.0)), pos2(area.max.x, sy(0.0))], Stroke::new(1.0, th.axis));
    }

    let clip = painter.with_clip_rect(area.expand(1.0));
    for (i, (_, s)) in data.series.iter().enumerate() {
        let col = SERIES[i % SERIES.len()];
        let mut seg: Vec<egui::Pos2> = vec![];
        let flush = |seg: &mut Vec<egui::Pos2>| {
            if seg.len() > 1 {
                clip.line(std::mem::take(seg), Stroke::new(2.0, col));
            } else if seg.len() == 1 {
                clip.circle_filled(seg[0], 2.5, col);
                seg.clear();
            }
        };
        for p in s {
            if p[0].is_finite() && p[1].is_finite() {
                seg.push(pos2(sx(p[0]), sy(p[1])));
            } else {
                flush(&mut seg);
            }
        }
        flush(&mut seg);
    }

    // Legend and axis name.
    let mut ly = rect.min.y + 10.0;
    for (i, (name, _)) in data.series.iter().enumerate() {
        let col = SERIES[i % SERIES.len()];
        let g = painter.layout_no_wrap(name.clone(), FontId::proportional(12.0), th.text);
        let w = g.size().x;
        let lx = rect.max.x - 18.0 - w;
        painter.rect_filled(Rect::from_min_size(pos2(lx - 22.0, ly - 1.0), egui::vec2(w + 30.0, 18.0)), 4.0, th.plot_bg.gamma_multiply(0.9));
        painter.line_segment([pos2(lx - 18.0, ly + 8.0), pos2(lx - 5.0, ly + 8.0)], Stroke::new(2.5, col));
        painter.galley(pos2(lx, ly), g, th.text);
        ly += 18.0;
    }
    painter.text(pos2(area.center().x, rect.max.y - 4.0), Align2::CENTER_BOTTOM, xlabel, FontId::proportional(12.0), th.muted);
    if let Some(e) = &data.error {
        painter.text(pos2(area.min.x + 4.0, area.min.y + 4.0), Align2::LEFT_TOP, e, FontId::proportional(11.0), th.error);
    }
}

fn colormap_3d(t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    // Smooth perceptual ramp: deep blue -> teal -> amber -> coral.
    let stops = [
        (0.00f32, [48.0f32, 88.0, 195.0]),
        (0.35f32, [38.0, 178.0, 166.0]),
        (0.70f32, [232.0, 184.0, 56.0]),
        (1.00f32, [228.0, 79.0, 96.0]),
    ];
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let u = if (t1 - t0) > 1e-6 { (t - t0) / (t1 - t0) } else { 0.0 };
            let r = (c0[0] + (c1[0] - c0[0]) * u).round() as u8;
            let g = (c0[1] + (c1[1] - c0[1]) * u).round() as u8;
            let b = (c0[2] + (c1[2] - c0[2]) * u).round() as u8;
            return Color32::from_rgb(r, g, b);
        }
    }
    Color32::from_rgb(228, 79, 96)
}

fn fill_quad(painter: &egui::Painter, points: [egui::Pos2; 4], color: Color32) {
    let mut mesh = egui::Mesh::default();
    push_quad(&mut mesh, points, color);
    painter.add(egui::Shape::mesh(mesh));
}

fn push_quad(mesh: &mut egui::Mesh, points: [egui::Pos2; 4], color: Color32) {
    let first = mesh.vertices.len() as u32;
    for point in points {
        mesh.colored_vertex(point, color);
    }
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first, first + 2, first + 3);
}

fn plot_frame(painter: &egui::Painter, rect: Rect, th: &Theme) {
    painter.rect_filled(rect, 6.0, th.plot_bg);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
}

fn plot_message(painter: &egui::Painter, rect: Rect, data: &PlotData, th: &Theme) {
    painter.text(rect.center(), Align2::CENTER_CENTER,
        data.error.as_deref().unwrap_or("Nothing to plot yet"),
        FontId::proportional(13.0), if data.error.is_some() { th.error } else { th.muted });
}

pub fn paint_polar(painter: &egui::Painter, rect: Rect, data: &PlotData, th: &Theme) {
    plot_frame(painter, rect, th);
    if data.polar_series.is_empty() {
        plot_message(painter, rect, data, th);
        return;
    }
    let max_radius = data.polar_series.iter().flat_map(|(_, points)| points)
        .map(|&(_, r)| r.abs()).filter(|r| r.is_finite()).fold(0.0, f64::max);
    let step = nice_step(max_radius, 4.0);
    let limit = (4.0 * step).max(max_radius);
    let size = (rect.width().min(rect.height()) / 2.0 - 25.0).max(4.0);
    let center = rect.center();
    let point = |angle: f64, fraction: f32| {
        center + egui::vec2(angle.cos() as f32, -angle.sin() as f32) * (size * fraction)
    };
    let font = FontId::proportional(10.0);
    for i in 1..=4 {
        let fraction = i as f32 / 4.0;
        painter.circle_stroke(center, size * fraction, Stroke::new(1.0, th.grid));
        painter.text(point(std::f64::consts::FRAC_PI_4, fraction), Align2::LEFT_BOTTOM,
            math::fmt_num_text(limit * f64::from(fraction), 3), font.clone(), th.muted);
    }
    for i in 0..12 {
        let angle = std::f64::consts::TAU * f64::from(i) / 12.0;
        painter.line_segment([center, point(angle, 1.0)], Stroke::new(1.0, th.grid));
        if i % 3 == 0 {
            painter.text(point(angle, 1.0 + 13.0 / size), Align2::CENTER_CENTER,
                format!("{}°", 30 * i), font.clone(), th.muted);
        }
    }
    let clip = painter.with_clip_rect(rect.shrink(2.0));
    for (i, (name, points)) in data.polar_series.iter().enumerate() {
        let color = SERIES[i % SERIES.len()];
        for segment in points.split(|(_, r)| !r.is_finite()) {
            if segment.len() >= 2 {
                clip.line(segment.iter().map(|&(angle, r)| point(angle, (r / limit) as f32)).collect(),
                    Stroke::new(2.0, color));
            } else if let Some(&(angle, r)) = segment.first() {
                clip.circle_filled(point(angle, (r / limit) as f32), 2.0, color);
            }
        }
        clip.text(rect.right_top() + egui::vec2(-8.0, 6.0 + 14.0 * i as f32),
            Align2::RIGHT_TOP, name, font.clone(), color);
    }
    if let Some(error) = &data.error {
        clip.text(rect.left_top() + egui::vec2(8.0, 6.0), Align2::LEFT_TOP, error, font, th.error);
    }
}

fn grid_area(rect: Rect) -> Rect {
    Rect::from_min_max(pos2(rect.min.x + 43.0, rect.min.y + 24.0), pos2(rect.max.x - 19.0, rect.max.y - 28.0))
}

fn grid_projection(area: Rect, xs: &[f64], ys: &[f64]) -> impl Fn(f64, f64) -> egui::Pos2 + use<> {
    let (x0, x1) = (xs[0], xs[xs.len() - 1]);
    let (y0, y1) = (ys[0], ys[ys.len() - 1]);
    move |x, y| {
        let fraction = |v, a, b| if b == a { 0.5 } else { ((v - a) / (b - a)) as f32 };
        pos2(area.left() + area.width() * fraction(x, x0, x1),
            area.bottom() - area.height() * fraction(y, y0, y1))
    }
}

fn grid_axes(painter: &egui::Painter, area: Rect, xs: &[f64], ys: &[f64], th: &Theme) {
    let font = FontId::proportional(10.0);
    let stroke = Stroke::new(1.0, th.axis);
    painter.rect_stroke(area, 0.0, stroke, egui::StrokeKind::Inside);
    for i in 0..=4 {
        let t = f64::from(i) / 4.0;
        let x = pos2(area.left() + t as f32 * area.width(), area.bottom());
        let y = pos2(area.left(), area.bottom() - t as f32 * area.height());
        painter.line_segment([x, x + egui::vec2(0.0, 3.0)], stroke);
        painter.line_segment([y, y - egui::vec2(3.0, 0.0)], stroke);
        painter.text(x + egui::vec2(0.0, 4.0), Align2::CENTER_TOP,
            math::fmt_num_text((1.0 - t) * xs[0] + t * xs[xs.len() - 1], 3), font.clone(), th.muted);
        painter.text(y - egui::vec2(5.0, 0.0), Align2::RIGHT_CENTER,
            math::fmt_num_text((1.0 - t) * ys[0] + t * ys[ys.len() - 1], 3), font.clone(), th.muted);
    }
    painter.text(area.right_bottom() + egui::vec2(3.0, 15.0), Align2::RIGHT_TOP, "x", font.clone(), th.text);
    painter.text(area.left_top() - egui::vec2(7.0, 3.0), Align2::RIGHT_BOTTOM, "y", font, th.text);
}

pub fn paint_contour(painter: &egui::Painter, rect: Rect, data: &PlotData, th: &Theme) {
    plot_frame(painter, rect, th);
    let Some(s) = &data.surface else {
        plot_message(painter, rect, data, th);
        return;
    };
    let area = grid_area(rect);
    let project = grid_projection(area, &s.xs, &s.ys);
    let clip = painter.with_clip_rect(area);
    let mut isolines = Vec::new();
    let span = s.zmax - s.zmin;
    for r in 0..s.rows - 1 {
        for c in 0..s.cols - 1 {
            let i = r * s.cols + c;
            let zs = [s.zs[i], s.zs[i + 1], s.zs[i + s.cols + 1], s.zs[i + s.cols]];
            if !zs.iter().all(|z| z.is_finite()) {
                continue;
            }
            let points = [
                project(s.xs[c], s.ys[r]), project(s.xs[c + 1], s.ys[r]),
                project(s.xs[c + 1], s.ys[r + 1]), project(s.xs[c], s.ys[r + 1]),
            ];
            let mean = zs.iter().map(|z| z / 4.0).sum::<f64>();
            fill_quad(&clip, points, colormap_3d(((mean - s.zmin) / span) as f32));
            for level in 1..=9 {
                let z = s.zmin + span * f64::from(level) / 10.0;
                let edges: Vec<_> = (0..4).filter_map(|a| {
                    let b = (a + 1) % 4;
                    ((zs[a] < z) != (zs[b] < z)).then(|| points[a].lerp(points[b], ((z - zs[a]) / (zs[b] - zs[a])) as f32))
                }).collect();
                match edges.as_slice() {
                    [a, b] => isolines.push([*a, *b]),
                    [a, b, c, d] if (mean < z) == (zs[0] < z) => isolines.extend([[*a, *b], [*c, *d]]),
                    [a, b, c, d] => isolines.extend([[*a, *d], [*b, *c]]),
                    _ => {}
                }
            }
        }
    }
    for segment in isolines {
        clip.line_segment(segment, Stroke::new(1.0, Color32::from_black_alpha(160)));
    }
    grid_axes(painter, area, &s.xs, &s.ys, th);
    painter.text(rect.right_top() + egui::vec2(-9.0, 5.0), Align2::RIGHT_TOP,
        format!("z: [{} .. {}]", math::fmt_num_text(s.zmin, 3), math::fmt_num_text(s.zmax, 3)),
        FontId::proportional(11.0), th.muted);
}

pub fn paint_vector_field(painter: &egui::Painter, rect: Rect, data: &PlotData, th: &Theme) {
    plot_frame(painter, rect, th);
    let Some(field) = &data.vector_field else {
        plot_message(painter, rect, data, th);
        return;
    };
    let area = grid_area(rect);
    let project = grid_projection(area, &field.xs, &field.ys);
    let spacing = (area.width() / (field.xs.len() - 1) as f32)
        .min(area.height() / (field.ys.len() - 1) as f32);
    let xspan = field.xs[field.xs.len() - 1] - field.xs[0];
    let yspan = field.ys[0] - field.ys[field.ys.len() - 1];
    let scale = xspan.abs().min(yspan.abs());
    let sx = f64::from(area.width()) * (scale / xspan);
    let sy = f64::from(area.height()) * (scale / yspan);
    let max_len = field.us.iter().zip(&field.vs).map(|(&u, &v)| u.hypot(v))
        .filter(|m| m.is_finite()).fold(0.0, f64::max);
    let clip = painter.with_clip_rect(area.expand(3.0));
    for (row, &y) in field.ys.iter().enumerate() {
        for (col, &x) in field.xs.iter().enumerate() {
            let i = row * field.xs.len() + col;
            let (u, v) = (field.us[i], field.vs[i]);
            let length = u.hypot(v);
            let center = project(x, y);
            if length == 0.0 {
                clip.circle_filled(center, 1.5, th.muted);
            } else if length.is_finite() {
                let fraction = (length / max_len) as f32;
                let dx = (u / length) * sx;
                let dy = (v / length) * sy;
                let projected_length = dx.hypot(dy);
                if projected_length == 0.0 {
                    continue;
                }
                let direction = egui::vec2((dx / projected_length) as f32, (dy / projected_length) as f32);
                let delta = direction * (spacing * 0.8 * fraction);
                clip.arrow(center - delta * 0.5, delta, Stroke::new(1.5, colormap_3d(fraction)));
            }
        }
    }
    grid_axes(painter, area, &field.xs, &field.ys, th);
}

type ProjectedVertex = (egui::Pos2, f32, f32);

fn paint_scatter3d(painter: &egui::Painter, verts: &[Option<ProjectedVertex>]) {
    let mut points: Vec<_> = verts.iter().flatten().copied().collect();
    points.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (point, _, z) in points {
        painter.circle_filled(point, 2.6, colormap_3d(z));
    }
}

fn paint_bar3d(
    painter: &egui::Painter,
    surface: &crate::model::Surface3d,
    verts: &[Option<ProjectedVertex>],
    project: impl Fn(f32, f32, f32) -> (egui::Pos2, f32),
    xy: impl Fn(usize, usize) -> (f32, f32),
) {
    let (rows, cols) = (surface.rows, surface.cols);
    let x_half = 0.66 / (cols - 1) as f32;
    let y_half = 0.66 / (rows - 1) as f32;
    let zspan = (surface.zmax - surface.zmin).abs().max(1e-12);
    let base = ((-surface.zmin / zspan).clamp(0.0, 1.0) * 2.0 - 1.0) as f32;
    let mut faces = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let Some((_, _, fraction)) = verts[r * cols + c] else { continue };
            let z = 2.0 * fraction - 1.0;
            if z == base {
                continue;
            }
            let (x, y) = xy(r, c);
            let corners = [
                (x - x_half, y - y_half), (x + x_half, y - y_half),
                (x + x_half, y + y_half), (x - x_half, y + y_half),
            ];
            let top = corners.map(|(x, y)| project(x, y, z));
            let bottom = corners.map(|(x, y)| project(x, y, base));
            let color = colormap_3d(fraction);
            let shade = |factor| {
                let channel = |value| (f32::from(value) * factor) as u8;
                Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
            };
            let mut face = |vertices: [(egui::Pos2, f32); 4], color| {
                let depth = vertices.iter().map(|p| p.1).sum::<f32>() * 0.25;
                faces.push((depth, vertices.map(|p| p.0), color));
            };
            face(top, color);
            face(bottom, shade(0.68));
            for i in 0..4 {
                let j = (i + 1) % 4;
                face([bottom[i], bottom[j], top[j], top[i]], shade(if i % 2 == 0 { 0.72 } else { 0.86 }));
            }
        }
    }
    faces.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut mesh = egui::Mesh::default();
    for (_, points, fill) in faces {
        push_quad(&mut mesh, points, fill);
    }
    painter.add(egui::Shape::mesh(mesh));
}

pub fn paint_3d(painter: &egui::Painter, rect: Rect, data: &PlotData, kind: PlotKind, yaw: f32, pitch: f32, th: &Theme) {
    painter.rect_filled(rect, 6.0, th.plot_bg);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);

    let Some(surf) = data.surface.as_ref() else {
        let msg = data.error.clone().unwrap_or_else(|| "Nothing to plot yet (3D)".into());
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(13.0),
            if data.error.is_some() { th.error } else { th.muted },
        );
        return;
    };

    if surf.rows < 2 || surf.cols < 2 || surf.xs.len() != surf.cols || surf.ys.len() != surf.rows {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Invalid 3D grid", FontId::proportional(13.0), th.error);
        return;
    }

    let xmin = surf.xs.iter().copied().fold(f64::INFINITY, f64::min);
    let xmax = surf.xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let ymin = surf.ys.iter().copied().fold(f64::INFINITY, f64::min);
    let ymax = surf.ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let xspan = (xmax - xmin).abs().max(1e-12);
    let yspan = (ymax - ymin).abs().max(1e-12);
    let zspan = (surf.zmax - surf.zmin).abs().max(1e-12);

    let (syaw, cyaw) = yaw.sin_cos();
    let (spitch, cpitch) = pitch.sin_cos();
    let center = rect.center() + egui::vec2(4.0, 2.0);
    let scale = (rect.width().min(rect.height()) * 0.25).max(20.0);

    let project = |nx: f32, ny: f32, nz: f32| -> (egui::Pos2, f32) {
        // Rotate around vertical Z by `yaw`, then tilt toward viewer by `pitch`.
        let rx = nx * cyaw - ny * syaw;
        let ry = nx * syaw + ny * cyaw;
        let py = ry * cpitch - nz * spitch; // depth (larger = closer or further depending on sign)
        let pz = ry * spitch + nz * cpitch;
        (pos2(center.x + rx * scale, center.y - pz * scale), py)
    };

    let clip = painter.with_clip_rect(rect.shrink(4.0));

    // Draw 3D bounding cube wireframe in back.
    let corners = [
        (-1.0f32, -1.0f32, -1.0f32),
        (1.0, -1.0, -1.0),
        (1.0, 1.0, -1.0),
        (-1.0, 1.0, -1.0),
        (-1.0, -1.0, 1.0),
        (1.0, -1.0, 1.0),
        (1.0, 1.0, 1.0),
        (-1.0, 1.0, 1.0),
    ];
    let p_corners: Vec<egui::Pos2> = corners.iter().map(|&(x, y, z)| project(x, y, z).0).collect();
    let box_stroke = Stroke::new(1.0, th.grid);
    for &(a, b) in &[
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ] {
        clip.line_segment([p_corners[a], p_corners[b]], box_stroke);
    }

    // Project grid vertices and keep the projection common to all 3D plot types.
    let rows = surf.rows;
    let cols = surf.cols;
    let xy = |r: usize, c: usize| {
        let (x, y) = match (&surf.px, &surf.py) {
            (Some(px), Some(py)) => (px[r * cols + c], py[r * cols + c]),
            _ => (surf.xs[c], surf.ys[r]),
        };
        (
            ((x - xmin) / xspan * 2.0 - 1.0) as f32,
            ((y - ymin) / yspan * 2.0 - 1.0) as f32,
        )
    };
    let mut verts = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            let z = surf.zs[r * cols + c];
            verts.push(z.is_finite().then(|| {
                let (x, y) = xy(r, c);
                let fraction = ((z - surf.zmin) / zspan) as f32;
                let (point, depth) = project(x, y, 2.0 * fraction - 1.0);
                (point, depth, fraction)
            }));
        }
    }

    match kind {
        PlotKind::Scatter3d => paint_scatter3d(&clip, &verts),
        PlotKind::Bar3d => paint_bar3d(&clip, surf, &verts, project, xy),
        _ => {
            let mut quads = Vec::with_capacity((rows - 1) * (cols - 1));
            for r in 0..(rows - 1) {
                for c in 0..(cols - 1) {
                    let i00 = r * cols + c;
                    let i10 = r * cols + c + 1;
                    let i11 = (r + 1) * cols + c + 1;
                    let i01 = (r + 1) * cols + c;
                    if let (Some(v00), Some(v10), Some(v11), Some(v01)) =
                        (verts[i00], verts[i10], verts[i11], verts[i01])
                    {
                        let avg_depth = 0.25 * (v00.1 + v10.1 + v11.1 + v01.1);
                        let avg_z = 0.25 * (v00.2 + v10.2 + v11.2 + v01.2);
                        quads.push((avg_depth, [v00.0, v10.0, v11.0, v01.0], colormap_3d(avg_z)));
                    }
                }
            }
            quads.sort_by(|a, b| b.0.total_cmp(&a.0));
            let stroke = Stroke::new(0.8, Color32::from_rgba_unmultiplied(15, 18, 25, 120));
            for (_, points, fill) in quads {
                fill_quad(&clip, points, fill);
                for i in 0..4 {
                    clip.line_segment([points[i], points[(i + 1) % 4]], stroke);
                }
            }
        }
    }

    // Draw outer 3D X, Y, and Z axes with numeric ticks & labels.
    let z_base = if spitch >= 0.0 { -1.0f32 } else { 1.0f32 };
    let pick_bottom = |candidates: [((f32, f32, f32), (f32, f32, f32)); 2]| {
        candidates
            .into_iter()
            .max_by(|(a0, a1), (b0, b1)| {
                let ma = 0.5 * (project(a0.0, a0.1, a0.2).0.y + project(a1.0, a1.1, a1.2).0.y);
                let mb = 0.5 * (project(b0.0, b0.1, b0.2).0.y + project(b1.0, b1.1, b1.2).0.y);
                ma.total_cmp(&mb)
            })
            .unwrap()
    };
    let (x0_3d, x1_3d) = pick_bottom([((-1.0, -1.0, z_base), (1.0, -1.0, z_base)), ((-1.0, 1.0, z_base), (1.0, 1.0, z_base))]);
    let (y0_3d, y1_3d) = pick_bottom([((-1.0, -1.0, z_base), (-1.0, 1.0, z_base)), ((1.0, -1.0, z_base), (1.0, 1.0, z_base))]);
    let (z0_3d, z1_3d) = [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .into_iter()
        .map(|(sx, sy)| ((sx, sy, -1.0), (sx, sy, 1.0)))
        .min_by(|(a0, a1), (b0, b1)| {
            let ma = 0.5 * (project(a0.0, a0.1, a0.2).0.x + project(a1.0, a1.1, a1.2).0.x);
            let mb = 0.5 * (project(b0.0, b0.1, b0.2).0.x + project(b1.0, b1.1, b1.2).0.x);
            ma.total_cmp(&mb)
        })
        .unwrap();

    let axis_stroke = Stroke::new(1.4, th.axis);
    let tick_font = FontId::proportional(10.0);
    let title_font = FontId::proportional(11.5);
    let draw_axis = |a: (f32, f32, f32), b: (f32, f32, f32), vmin: f64, vmax: f64, label: &str, force_left: bool| {
        let p0 = project(a.0, a.1, a.2).0;
        let p1 = project(b.0, b.1, b.2).0;
        clip.line_segment([p0, p1], axis_stroke);
        let mid = pos2(0.5 * (p0.x + p1.x), 0.5 * (p0.y + p1.y));
        let out_dir = if force_left {
            egui::vec2(-1.0, 0.0)
        } else {
            let v = mid - center;
            let n = if v.length() > 1e-3 { v.normalized() } else { egui::vec2(0.0, 1.0) };
            egui::vec2(n.x, n.y.max(0.35)).normalized()
        };
        let align = if out_dir.x < -0.35 {
            Align2::RIGHT_CENTER
        } else if out_dir.x > 0.35 {
            Align2::LEFT_CENTER
        } else if out_dir.y >= 0.0 {
            Align2::CENTER_TOP
        } else {
            Align2::CENTER_BOTTOM
        };
        for k in 0..=4 {
            let t = k as f32 / 4.0;
            let tp = pos2(p0.x + (p1.x - p0.x) * t, p0.y + (p1.y - p0.y) * t);
            clip.line_segment([tp, tp + out_dir * 4.5], axis_stroke);
            let val = vmin + (vmax - vmin) * (k as f64 / 4.0);
            clip.text(tp + out_dir * 7.0, align, math::fmt_num_text(val, 2), tick_font.clone(), th.muted);
        }
        let title_off = if force_left { 28.0 } else { 22.0 };
        clip.text(mid + out_dir * title_off, align, label, title_font.clone(), th.text);
    };
    draw_axis(x0_3d, x1_3d, xmin, xmax, "x", false);
    draw_axis(y0_3d, y1_3d, ymin, ymax, "y", false);
    draw_axis(z0_3d, z1_3d, surf.zmin, surf.zmax, "z", true);

    // Compact legend in top corners.
    let small = FontId::proportional(11.0);
    painter.text(pos2(rect.min.x + 10.0, rect.min.y + 8.0), Align2::LEFT_TOP, &surf.label, FontId::proportional(12.0), th.text);
    painter.text(
        pos2(rect.max.x - 10.0, rect.min.y + 8.0),
        Align2::RIGHT_TOP,
        format!("z: [{} .. {}]", math::fmt_num_text(surf.zmin, 2), math::fmt_num_text(surf.zmax, 2)),
        small,
        th.muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, PlotSpec, Sheet, calculate};

    #[test]
    fn new_plots_produce_finite_geometry() {
        let context = egui::Context::default();
        let theme = Theme::dark();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 280.0));
        for spec in [
            PlotSpec::default_polar(), PlotSpec::default_contour(), PlotSpec::default_scatter3d(),
            PlotSpec::default_bar3d(), PlotSpec::default_vector_field(),
        ] {
            let kind = spec.effective_kind();
            let mut sheet = Sheet::default();
            let id = sheet.add(Kind::Plot, 0.0, 0.0, "");
            sheet.get_mut(id).unwrap().plot = Some(spec);
            let results = calculate(&sheet);
            let data = results.results[&id].plot.as_ref().unwrap();
            let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.painter();
                match kind {
                    PlotKind::Polar => paint_polar(painter, rect, data, &theme),
                    PlotKind::Contour => paint_contour(painter, rect, data, &theme),
                    PlotKind::VectorField => paint_vector_field(painter, rect, data, &theme),
                    _ => paint_3d(painter, rect, data, kind, 0.8, -0.5, &theme),
                }
            });
            output.textures_delta.clear();
            let shape_count = output.shapes.iter().filter(|shape| match kind {
                PlotKind::Polar => matches!(shape.shape, egui::Shape::Circle(_) | egui::Shape::Path(_)),
                PlotKind::Contour | PlotKind::Bar3d => matches!(shape.shape, egui::Shape::Mesh(_)),
                PlotKind::Scatter3d => matches!(shape.shape, egui::Shape::Circle(_)),
                PlotKind::VectorField => matches!(shape.shape, egui::Shape::LineSegment { .. }),
                _ => false,
            }).count();
            assert!(shape_count > 0, "{kind:?}");
            for primitive in context.tessellate(output.shapes, output.pixels_per_point) {
                if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive {
                    assert!(mesh.is_valid());
                    assert!(mesh.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()));
                }
            }
        }
    }
}
