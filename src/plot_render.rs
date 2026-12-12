//! Software plotting for reports and headless callers.
use crate::{
    math::Env,
    model::{self, PlotData, PlotKind, PlotSpec, Surface3d, VectorField2d},
};
use image::{ImageEncoder, Rgb, RgbImage};
use std::f64::consts::TAU;

type Color = [u8; 3];
type Point = [f64; 2];
const SERIES: [Color; 6] = [
    [22, 99, 184],
    [209, 85, 40],
    [6, 135, 105],
    [142, 65, 161],
    [171, 109, 0],
    [12, 123, 150],
];

pub fn render_plot_png(
    spec: &PlotSpec,
    env: &Env,
    width: u32,
    height: u32,
    light_theme: bool,
) -> Result<Vec<u8>, String> {
    render_data_png(
        spec,
        &model::plot_data(spec, env),
        width,
        height,
        light_theme,
    )
}

pub fn render_data_png(
    spec: &PlotSpec,
    data: &PlotData,
    width: u32,
    height: u32,
    light_theme: bool,
) -> Result<Vec<u8>, String> {
    if !(160..=4096).contains(&width)
        || !(120..=4096).contains(&height)
        || width as u64 * height as u64 > 8_388_608
    {
        return Err(
            "plot size must be 160–4096 px wide, 120–4096 px high and at most 8,388,608 pixels"
                .into(),
        );
    }
    if let Some(s) = &data.surface
        && (s.rows < 2
            || s.cols < 2
            || s.zs.len() != s.rows.saturating_mul(s.cols)
            || s.xs.len() != s.cols
            || s.ys.len() != s.rows
            || s.xs.iter().chain(&s.ys).any(|x| !x.is_finite())
            || !s.zmin.is_finite()
            || !s.zmax.is_finite()
            || s.zmin >= s.zmax)
    {
        return Err("invalid surface dimensions or axis bounds".into());
    }
    if let Some(v) = &data.vector_field
        && (v.xs.is_empty()
            || v.ys.is_empty()
            || v.us.len() != v.xs.len().saturating_mul(v.ys.len())
            || v.vs.len() != v.us.len()
            || v.xs.iter().chain(&v.ys).any(|x| !x.is_finite()))
    {
        return Err("invalid vector field dimensions or axes".into());
    }
    let mut c = Canvas::new(width, height, light_theme);
    match spec.effective_kind() {
        PlotKind::Xy if !data.series.is_empty() => cartesian(&mut c, spec, data)?,
        PlotKind::Polar if !data.polar_series.is_empty() => polar(&mut c, data)?,
        PlotKind::Contour if data.surface.is_some() => {
            contour(&mut c, spec, data.surface.as_ref().unwrap())
        }
        PlotKind::Surface3d | PlotKind::Scatter3d | PlotKind::Bar3d if data.surface.is_some() => {
            surface(&mut c, spec, data.surface.as_ref().unwrap())
        }
        PlotKind::VectorField if data.vector_field.is_some() => {
            vectors(&mut c, spec, data.vector_field.as_ref().unwrap())?
        }
        _ => {
            return Err(data
                .error
                .clone()
                .unwrap_or_else(|| "plot has no data".into()));
        }
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            c.image.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
    Ok(png)
}

struct Canvas {
    image: RgbImage,
    fg: Color,
    grid: Color,
    bg: Color,
    light: bool,
}
impl Canvas {
    fn new(w: u32, h: u32, light: bool) -> Self {
        let (bg, fg, grid) = if light {
            ([255, 255, 255], [35, 43, 54], [222, 228, 235])
        } else {
            ([24, 29, 39], [222, 229, 242], [61, 72, 88])
        };
        Self {
            image: RgbImage::from_pixel(w, h, Rgb(bg)),
            fg,
            grid,
            bg,
            light,
        }
    }
    fn color(&self, i: usize) -> Color {
        let a = SERIES[i % SERIES.len()];
        if self.light {
            a
        } else {
            a.map(|x| (x as u16 * 3 / 4 + 63) as u8)
        }
    }
    fn put(&mut self, x: i32, y: i32, color: Color) {
        if let Some(p) = self.image.get_pixel_mut_checked(x as u32, y as u32) {
            *p = Rgb(color);
        }
    }
    fn line(&mut self, a: Point, b: Point, color: Color, wide: bool) {
        if a.iter()
            .chain(&b)
            .any(|x| !x.is_finite() || x.abs() > 8192.0)
        {
            return;
        }
        let (mut x, mut y) = (a[0].round() as i32, a[1].round() as i32);
        let (ex, ey) = (b[0].round() as i32, b[1].round() as i32);
        let dx = (ex - x).abs();
        let dy = -(ey - y).abs();
        let (sx, sy) = ((ex - x).signum(), (ey - y).signum());
        let mut err = dx + dy;
        loop {
            self.put(x, y, color);
            if wide {
                if dx >= -dy {
                    self.put(x, y + 1, color);
                } else {
                    self.put(x + 1, y, color);
                }
            }
            if (x, y) == (ex, ey) {
                break;
            }
            let delta = 2 * err;
            if delta >= dy {
                err += dy;
                x += sx;
            }
            if delta <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    fn rect(&mut self, a: Point, b: Point, color: Color) {
        let (w, h) = (self.image.width() as i32, self.image.height() as i32);
        for y in (a[1].min(b[1]).floor() as i32).max(0)..=(a[1].max(b[1]).ceil() as i32).min(h - 1)
        {
            for x in
                (a[0].min(b[0]).floor() as i32).max(0)..=(a[0].max(b[0]).ceil() as i32).min(w - 1)
            {
                self.put(x, y, color);
            }
        }
    }
    fn triangle(&mut self, mut p: [Point; 3], color: Color) {
        p.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let get_x = |a: Point, b: Point, y: f64| {
            if a[1] == b[1] {
                a[0]
            } else {
                a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
            }
        };
        for y in (p[0][1].ceil() as i32).max(0)
            ..=(p[2][1].floor() as i32).min(self.image.height() as i32 - 1)
        {
            let fy = y as f64;
            let x0 = get_x(p[0], p[2], fy);
            let x1 = if fy < p[1][1] {
                get_x(p[0], p[1], fy)
            } else {
                get_x(p[1], p[2], fy)
            };
            for x in (x0.min(x1).ceil() as i32).max(0)
                ..=(x0.max(x1).floor() as i32).min(self.image.width() as i32 - 1)
            {
                self.put(x, y, color);
            }
        }
    }
    fn text(&mut self, x: f64, y: f64, text: &str, color: Color, max: usize) {
        let mut x = x.round() as i32;
        let y = y.round() as i32;
        for ch in text.chars().take(max) {
            for (r, mask) in glyph(ch).into_iter().enumerate() {
                for col in 0..5 {
                    if mask & (16 >> col) != 0 {
                        self.put(x + col, y + r as i32, color);
                    }
                }
            }
            x += 6;
        }
    }
    fn dot(&mut self, p: Point, color: Color) {
        let [x, y] = p.map(|x| x.round() as i32);
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dx * dx + dy * dy <= 5 {
                    self.put(x + dx, y + dy, color);
                }
            }
        }
    }
    fn arrow(&mut self, a: Point, b: Point, color: Color) {
        self.line(a, b, color, true);
        let dir = (b[1] - a[1]).atan2(b[0] - a[0]);
        let length = ((b[1] - a[1]).hypot(b[0] - a[0]) * 0.35).min(7.0);
        for theta in [dir - 0.55, dir + 0.55] {
            self.line(
                b,
                [b[0] - length * theta.cos(), b[1] - length * theta.sin()],
                color,
                false,
            );
        }
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
}
impl Bounds {
    fn new(xs: impl Iterator<Item = f64>, ys: impl Iterator<Item = f64>) -> Option<Self> {
        fn axis(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
            let (lo, hi) = values
                .filter(|n| n.is_finite())
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), n| {
                    (a.min(n), b.max(n))
                });
            if !lo.is_finite() {
                return None;
            }
            if lo == hi {
                let pad = lo.abs().max(1.0) * 0.05;
                Some(((lo - pad).max(-f64::MAX), (hi + pad).min(f64::MAX)))
            } else {
                Some((lo, hi))
            }
        }
        let (x0, x1) = axis(xs)?;
        let (y0, y1) = axis(ys)?;
        Some(Self { x0, x1, y0, y1 })
    }
    fn frac(n: f64, a: f64, b: f64) -> f64 {
        let span = b - a;
        if span.is_finite() {
            (n - a) / span
        } else {
            (n / 2.0 - a / 2.0) / (b / 2.0 - a / 2.0)
        }
    }
    fn project(self, p: Point, rect: [f64; 4]) -> Point {
        let [l, t, r, b] = rect;
        [
            l + (r - l) * Self::frac(p[0], self.x0, self.x1),
            b - (b - t) * Self::frac(p[1], self.y0, self.y1),
        ]
    }
}
fn plot_rect(c: &Canvas) -> [f64; 4] {
    [
        63.0,
        23.0,
        c.image.width() as f64 - 21.0,
        c.image.height() as f64 - 30.0,
    ]
}
fn tick(x: f64) -> String {
    if x == 0.0 {
        "0".into()
    } else if x.abs() >= 10000.0 || x.abs() < 0.01 {
        format!("{x:.1e}")
    } else {
        format!("{x:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}
fn decorate(c: &mut Canvas, rect: [f64; 4], b: Bounds, xlabel: &str, ylabel: &str, grid: bool) {
    let [l, t, r, d] = rect;
    for i in 0..=4 {
        let a = i as f64 / 4.0;
        let x = l + (r - l) * a;
        let y = d - (d - t) * a;
        c.line(
            [x, if grid { t } else { d - 4.0 }],
            [x, d + 4.0],
            c.grid,
            false,
        );
        c.line(
            [l - 4.0, y],
            [if grid { r } else { l + 4.0 }, y],
            c.grid,
            false,
        );
        let sx = tick(b.x0 * (1.0 - a) + b.x1 * a);
        let sy = tick(b.y0 * (1.0 - a) + b.y1 * a);
        c.text(x - sx.len() as f64 * 3.0, d + 8.0, &sx, c.fg, 10);
        c.text(
            (l - 8.0 - sy.len() as f64 * 6.0).max(1.0),
            y - 3.0,
            &sy,
            c.fg,
            10,
        );
    }
    c.line([l, t], [l, d], c.fg, false);
    c.line([l, d], [r, d], c.fg, false);
    if grid && b.x0 < 0.0 && b.x1 > 0.0 {
        let [x, _] = b.project([0.0, b.y0], rect);
        c.line([x, t], [x, d], c.grid, true);
    }
    if grid && b.y0 < 0.0 && b.y1 > 0.0 {
        let [_, y] = b.project([b.x0, 0.0], rect);
        c.line([l, y], [r, y], c.grid, true);
    }
    c.text(l, t - 13.0, ylabel, c.fg, 20);
    c.text(r - 26.0, d + 18.0, xlabel, c.fg, 5);
}

fn cartesian(c: &mut Canvas, spec: &PlotSpec, data: &PlotData) -> Result<(), String> {
    let bounds = Bounds::new(
        data.series
            .iter()
            .flat_map(|(_, p)| p.iter().filter(|v| v[1].is_finite()).map(|v| v[0])),
        data.series.iter().flat_map(|(_, p)| p.iter().map(|v| v[1])),
    )
    .ok_or("no finite XY points")?;
    let rect = plot_rect(c);
    decorate(c, rect, bounds, &spec.x, "Y", true);
    for (i, (label, points)) in data.series.iter().enumerate() {
        let color = c.color(i);
        for points in points.windows(2) {
            c.line(
                bounds.project(points[0], rect),
                bounds.project(points[1], rect),
                color,
                true,
            );
        }
        if let [point] = points.as_slice()
            && point.iter().all(|v| v.is_finite())
        {
            c.dot(bounds.project(*point, rect), color);
        }
        let available = ((rect[2] - rect[0]) / 6.0).floor() as usize;
        if i < 6 && i as f64 * 11.0 + rect[1] + 13.0 < rect[3] && available >= 8 {
            let max = available.min(23) - 4;
            let count = label.chars().count().min(max);
            let x = rect[2] - 6.0 * count as f64 - 27.0;
            let y = rect[1] + 5.0 + i as f64 * 11.0;
            c.rect([x - 3.0, y - 1.0], [rect[2] - 2.0, y + 8.0], c.bg);
            c.line([x, y + 3.0], [x + 13.0, y + 3.0], color, true);
            c.text(x + 18.0, y, label, c.fg, max);
        }
    }
    Ok(())
}

fn polar(c: &mut Canvas, data: &PlotData) -> Result<(), String> {
    let max = data
        .polar_series
        .iter()
        .flat_map(|(_, p)| p.iter().map(|(_, r)| r.abs()))
        .filter(|r| r.is_finite())
        .fold(0.0, f64::max)
        .max(f64::MIN_POSITIVE);
    let (w, h) = (c.image.width() as f64, c.image.height() as f64);
    let center = [w / 2.0, h / 2.0];
    let radius = w.min(h) / 2.0 - 23.0;
    let point = |theta: f64, r: f64| {
        [
            center[0] + radius * r * theta.cos(),
            center[1] - radius * r * theta.sin(),
        ]
    };
    for j in 1..=4 {
        for i in 0..96 {
            c.line(
                point(TAU * i as f64 / 96.0, j as f64 / 4.0),
                point(TAU * (i + 1) as f64 / 96.0, j as f64 / 4.0),
                c.grid,
                false,
            );
        }
    }
    for i in 0..12 {
        let theta = TAU * i as f64 / 12.0;
        c.line(center, point(theta, 1.0), c.grid, false);
        let [x, y] = point(theta, 1.12);
        c.text(x - 7.0, y - 4.0, &(i * 30).to_string(), c.fg, 3);
    }
    c.text(center[0] + 5.0, center[1] - 12.0, &tick(max), c.fg, 10);
    for (i, (_, series)) in data.polar_series.iter().enumerate() {
        let color = c.color(i);
        for p in series.windows(2) {
            c.line(
                point(p[0].0, p[0].1 / max),
                point(p[1].0, p[1].1 / max),
                color,
                true,
            );
        }
    }
    Ok(())
}

fn heat(t: f64) -> Color {
    let colors = [
        [39, 73, 137],
        [36, 155, 177],
        [120, 198, 136],
        [245, 195, 77],
        [188, 66, 54],
    ];
    let i = t.clamp(0.0, 1.0) * 4.0;
    let (a, b) = (colors[i.floor() as usize], colors[i.ceil() as usize]);
    std::array::from_fn(|j| ((1.0 - i.fract()) * a[j] as f64 + i.fract() * b[j] as f64) as u8)
}
fn axis_samples(len: usize) -> Vec<usize> {
    let step = (len - 1).div_ceil(96).max(1);
    (0..len - 1)
        .step_by(step)
        .chain(std::iter::once(len - 1))
        .collect()
}
fn z_level(s: &Surface3d, z: f64) -> f64 {
    Bounds::frac(z, s.zmin, s.zmax).clamp(0.0, 1.0)
}

fn contour(c: &mut Canvas, spec: &PlotSpec, s: &Surface3d) {
    let bounds = Bounds::new(s.xs.iter().copied(), s.ys.iter().copied()).unwrap();
    let mut rect = plot_rect(c);
    rect[2] -= 26.0;
    let rows = axis_samples(s.rows);
    let cols = axis_samples(s.cols);
    let mut isolines = Vec::new();
    for row in rows.windows(2) {
        for col in cols.windows(2) {
            let [r0, r1] = [row[0], row[1]];
            let [c0, c1] = [col[0], col[1]];
            let positions = [(r0, c0), (r0, c1), (r1, c1), (r1, c0)];
            let points = positions.map(|(i, j)| bounds.project([s.xs[j], s.ys[i]], rect));
            let heights = positions.map(|(i, j)| s.zs[i * s.cols + j]);
            if heights.iter().any(|z| !z.is_finite()) {
                continue;
            }
            let heights = heights.map(|z| z_level(s, z));
            c.rect(
                points[0],
                points[2],
                heat(heights.iter().sum::<f64>() / 4.0),
            );
            for k in 1..10 {
                let level = k as f64 / 10.0;
                let mut crossing = Vec::new();
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    if (heights[i] >= level) != (heights[j] >= level) {
                        let f = (level - heights[i]) / (heights[j] - heights[i]);
                        crossing.push(std::array::from_fn(|k| {
                            points[i][k] + f * (points[j][k] - points[i][k])
                        }));
                    }
                }
                if crossing.len() == 4
                    && (heights[0] >= level) != (heights.iter().sum::<f64>() / 4.0 >= level)
                {
                    crossing.rotate_left(1);
                }
                for p in crossing.chunks_exact(2) {
                    isolines.push([p[0], p[1]]);
                }
            }
        }
    }
    for [a, b] in isolines {
        c.line(a, b, [43, 64, 76], false);
    }
    decorate(c, rect, bounds, &spec.x, &spec.y, false);
    for i in 0..64 {
        let y = rect[1] + (rect[3] - rect[1]) * i as f64 / 64.0;
        let next = rect[1] + (rect[3] - rect[1]) * (i + 1) as f64 / 64.0;
        c.rect(
            [rect[2] + 6.0, y],
            [rect[2] + 16.0, next],
            heat(1.0 - i as f64 / 63.0),
        );
    }
    c.text(rect[2] + 18.0, rect[1], &tick(s.zmax), c.fg, 4);
    c.text(rect[2] + 18.0, rect[3] - 6.0, &tick(s.zmin), c.fg, 4);
}

fn surface(c: &mut Canvas, spec: &PlotSpec, s: &Surface3d) {
    let rect = plot_rect(c);
    let (xmid, ymid) = ((rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0);
    let scale = ((rect[2] - rect[0]).min(rect[3] - rect[1])) * 0.25;
    let yaw = if spec.yaw.is_finite() {
        spec.yaw as f64
    } else {
        0.65
    };
    let pitch = if spec.pitch.is_finite() {
        spec.pitch as f64
    } else {
        0.55
    };
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let bounds = Bounds::new(s.xs.iter().copied(), s.ys.iter().copied()).unwrap();
    let normalize = |r: usize, col: usize, z: f64| {
        let (x, y) = match (&s.px, &s.py) {
            (Some(px), Some(py)) => (px[r * s.cols + col], py[r * s.cols + col]),
            _ => (s.xs[col], s.ys[r]),
        };
        [
            2.0 * Bounds::frac(x, bounds.x0, bounds.x1) - 1.0,
            2.0 * Bounds::frac(y, bounds.y0, bounds.y1) - 1.0,
            2.0 * z_level(s, z) - 1.0,
        ]
    };
    let project = |[x, y, z]: [f64; 3]| {
        let rx = x * cy - y * sy;
        let ry = x * sy + y * cy;
        (
            [xmid + scale * rx, ymid - scale * (ry * sp + z * cp)],
            ry * cp - z * sp,
        )
    };
    let kind = spec.effective_kind();
    let rows = axis_samples(s.rows);
    let cols = axis_samples(s.cols);
    let mut faces = Vec::new();
    let mut points = Vec::new();
    let mut quad = |p: [[f64; 3]; 4], color: Color| {
        let p = p.map(project);
        faces.push((
            p.iter().map(|(_, d)| d).sum::<f64>(),
            p.map(|(p, _)| p),
            color,
        ));
    };
    if kind == PlotKind::Bar3d {
        let dx = (0.68 / (cols.len() - 1) as f64).min(0.38);
        let dy = (0.68 / (rows.len() - 1) as f64).min(0.38);
        let floor = 2.0 * z_level(s, 0.0) - 1.0;
        for &r in &rows {
            for &col in &cols {
                let value = s.zs[r * s.cols + col];
                if !value.is_finite() {
                    continue;
                }
                let [x, y, z] = normalize(r, col, value);
                let p = [
                    [x - dx, y - dy, z],
                    [x + dx, y - dy, z],
                    [x + dx, y + dy, z],
                    [x - dx, y + dy, z],
                ];
                let ground = p.map(|[x, y, _]| [x, y, floor]);
                let ink = heat(z_level(s, value));
                quad(p, ink);
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    let shade = if i % 2 == 0 { 0.72 } else { 0.86 };
                    quad(
                        [ground[i], ground[j], p[j], p[i]],
                        ink.map(|n| (n as f64 * shade) as u8),
                    );
                }
            }
        }
    } else if kind == PlotKind::Scatter3d {
        for &r in &rows {
            for &col in &cols {
                let z = s.zs[r * s.cols + col];
                if !z.is_finite() {
                    continue;
                }
                let (p, d) = project(normalize(r, col, z));
                points.push((d, p, heat(z_level(s, z))));
            }
        }
    } else {
        for r in rows.windows(2) {
            for col in cols.windows(2) {
                let cells = [
                    (r[0], col[0]),
                    (r[0], col[1]),
                    (r[1], col[1]),
                    (r[1], col[0]),
                ];
                let z = cells.map(|(r, col)| s.zs[r * s.cols + col]);
                if z.iter().any(|v| !v.is_finite()) {
                    continue;
                }
                quad(
                    std::array::from_fn(|i| normalize(cells[i].0, cells[i].1, z[i])),
                    heat(z.iter().map(|&z| z_level(s, z)).sum::<f64>() / 4.0),
                );
            }
        }
    }
    faces.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, p, color) in faces {
        c.triangle([p[0], p[1], p[2]], color);
        c.triangle([p[0], p[2], p[3]], color);
        let outline = color.map(|v| (v as f64 * 0.78) as u8);
        for i in 0..4 {
            c.line(p[i], p[(i + 1) % 4], outline, false);
        }
    }
    points.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, p, ink) in points {
        c.dot(p, ink);
    }
    let (o, _) = project([-1.0, -1.0, -1.0]);
    for (arg, label) in [
        ([1.25, -1.0, -1.0], &spec.x),
        ([-1.0, 1.25, -1.0], &spec.y),
        ([-1.0, -1.0, 1.25], &"Z".into()),
    ] {
        let (end, _) = project(arg);
        c.arrow(o, end, c.fg);
        c.text(end[0] + 3.0, end[1] - 6.0, label, c.fg, 7);
    }
}

fn vectors(c: &mut Canvas, spec: &PlotSpec, v: &VectorField2d) -> Result<(), String> {
    let b =
        Bounds::new(v.xs.iter().copied(), v.ys.iter().copied()).ok_or("no finite vector field")?;
    let rect = plot_rect(c);
    decorate(c, rect, b, &spec.x, &spec.y, true);
    let max =
        v.us.iter()
            .zip(&v.vs)
            .map(|(&u, &v)| u.hypot(v))
            .filter(|n| n.is_finite())
            .fold(0.0, f64::max);
    let step_x = (rect[2] - rect[0]) / v.xs.len().max(1) as f64;
    let step_y = (rect[3] - rect[1]) / v.ys.len().max(1) as f64;
    let area = step_x.min(step_y) * 0.85;
    for (i, &y) in v.ys.iter().enumerate() {
        for (j, &x) in v.xs.iter().enumerate() {
            let p = b.project([x, y], rect);
            let (u, w) = (v.us[i * v.xs.len() + j], v.vs[i * v.xs.len() + j]);
            let m = u.hypot(w);
            if !m.is_finite() {
                continue;
            }
            if m == 0.0 {
                c.dot(p, c.grid);
                continue;
            }
            let length = area * (0.2 + 0.8 * (m / max).sqrt());
            let (dx, dy) = (u / m * length / 2.0, -w / m * length / 2.0);
            c.arrow(
                [p[0] - dx, p[1] - dy],
                [p[0] + dx, p[1] + dy],
                heat(m / max),
            );
        }
    }
    Ok(())
}

fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        'A' | 'α' => [14, 17, 17, 31, 17, 17, 17],
        'B' | 'β' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 14],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        'θ' | 'Θ' => [14, 17, 17, 31, 17, 17, 14],
        'π' | 'Π' => [31, 10, 10, 10, 10, 10, 19],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        ',' => [0, 0, 0, 0, 6, 6, 4],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '*' => [0, 0, 21, 14, 21, 0, 0],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '^' => [4, 10, 17, 0, 0, 0, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        ' ' => [0; 7],
        '−' => [0, 0, 0, 31, 0, 0, 0],
        _ => [14, 17, 1, 2, 4, 0, 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rasterizes_each_plot_kind() {
        for kind in [
            PlotKind::Xy,
            PlotKind::Polar,
            PlotKind::Contour,
            PlotKind::Surface3d,
            PlotKind::Scatter3d,
            PlotKind::Bar3d,
            PlotKind::VectorField,
        ] {
            let mut spec = PlotSpec::default();
            spec.switch_kind(kind);
            let png = render_plot_png(&spec, &Env::standard(), 420, 280, true)
                .unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            let img = image::load_from_memory(&png).unwrap().to_rgb8();
            assert_eq!(img.dimensions(), (420, 280));
            assert!(img.pixels().filter(|p| **p != Rgb([255; 3])).count() > 100);
        }
    }
}
