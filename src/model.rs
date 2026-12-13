//! Worksheets: regions on a page, saving/loading, and the top-to-bottom calculation pass.

use crate::math::{self, Binding, Env, Expr, Shown, Stmt, UserFunc, Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Math,
    Text,
    Plot,
    Image,
}

pub fn text_heading(line: &str) -> Option<(u8, &str)> {
    let level = line.bytes().take_while(|&c| c == b'#').count();
    if !(1..=3).contains(&level) {
        return None;
    }
    let title = line[level..].strip_prefix(' ')?.trim();
    (!title.is_empty()).then_some((level as u8, title))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImageSpec {
    pub png_b64: String,
    pub w: f32,
    pub h: f32,
}

fn default_yaw() -> f32 {
    0.65
}
fn default_pitch() -> f32 {
    0.55
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlotKind {
    #[default]
    Xy,
    Surface3d,
    Polar,
    Contour,
    Scatter3d,
    Bar3d,
    VectorField,
}

impl PlotKind {
    pub fn orbits(self) -> bool {
        matches!(self, Self::Surface3d | Self::Scatter3d | Self::Bar3d)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlotSpec {
    /// The x-axis variable or expression, e.g. `x` or `t`.
    pub x: String,
    /// One or more curves, separated by `;`, e.g. `sin(x); cos(x)` (or `z(x,y)` / matrix for 3D).
    pub ys: String,
    #[serde(default)]
    pub xmin: String,
    #[serde(default)]
    pub xmax: String,
    pub w: f32,
    pub h: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_png_b64: Option<String>,
    #[serde(default)]
    pub is_3d: bool,
    #[serde(default)]
    pub kind: PlotKind,
    #[serde(default)]
    pub y: String,
    #[serde(default)]
    pub ymin: String,
    #[serde(default)]
    pub ymax: String,
    #[serde(default = "default_yaw")]
    pub yaw: f32,
    #[serde(default = "default_pitch")]
    pub pitch: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xmcd_item_b64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xmcd_item_encoding: Option<String>,
}

impl Default for PlotSpec {
    fn default() -> Self {
        PlotSpec {
            x: "x".into(),
            ys: Self::XY_EXAMPLE.into(),
            xmin: "-10".into(),
            xmax: "10".into(),
            w: 380.0,
            h: 240.0,
            preview_png_b64: None,
            is_3d: false,
            kind: PlotKind::Xy,
            y: "y".into(),
            ymin: "-3".into(),
            ymax: "3".into(),
            yaw: default_yaw(),
            pitch: default_pitch(),
            xmcd_item_b64: None,
            xmcd_item_encoding: None,
        }
    }
}

impl PlotSpec {
    const XY_EXAMPLE: &str = "sin(x)";
    const POLAR_EXAMPLE: &str = "1 + cos(θ)";
    const SURFACE_EXAMPLE: &str = "sin(x) * cos(y)";
    const BAR_EXAMPLE: &str = "[1,2,1;2,4,2;1,2,1]";
    const VECTOR_EXAMPLE: &str = "-y; x";

    pub fn effective_kind(&self) -> PlotKind {
        if self.kind == PlotKind::Xy && self.is_3d { PlotKind::Surface3d } else { self.kind }
    }

    pub fn default_3d() -> Self {
        PlotSpec {
            x: "x".into(),
            ys: Self::SURFACE_EXAMPLE.into(),
            xmin: "-3".into(),
            xmax: "3".into(),
            w: 400.0,
            h: 280.0,
            preview_png_b64: None,
            is_3d: true,
            kind: PlotKind::Xy,
            y: "y".into(),
            ymin: "-3".into(),
            ymax: "3".into(),
            yaw: default_yaw(),
            pitch: default_pitch(),
            xmcd_item_b64: None,
            xmcd_item_encoding: None,
        }
    }

    pub fn default_polar() -> Self {
        Self {
            kind: PlotKind::Polar, x: "θ".into(), ys: Self::POLAR_EXAMPLE.into(),
            xmin: "0".into(), xmax: "2π".into(), ..Self::default()
        }
    }

    pub fn default_contour() -> Self {
        Self { kind: PlotKind::Contour, is_3d: false, ..Self::default_3d() }
    }

    pub fn default_scatter3d() -> Self {
        Self { kind: PlotKind::Scatter3d, ..Self::default_3d() }
    }

    pub fn default_bar3d() -> Self {
        Self { kind: PlotKind::Bar3d, ys: Self::BAR_EXAMPLE.into(), ..Self::default_3d() }
    }

    pub fn default_vector_field() -> Self {
        Self { kind: PlotKind::VectorField, is_3d: false, ys: Self::VECTOR_EXAMPLE.into(), ..Self::default_3d() }
    }

    pub fn switch_kind(&mut self, new_kind: PlotKind) {
        let defaults = match new_kind {
            PlotKind::Xy => Self::default(),
            PlotKind::Polar => Self::default_polar(),
            PlotKind::Contour => Self::default_contour(),
            PlotKind::Surface3d => Self::default_3d(),
            PlotKind::Scatter3d => Self::default_scatter3d(),
            PlotKind::Bar3d => Self::default_bar3d(),
            PlotKind::VectorField => Self::default_vector_field(),
        };
        let untouched = matches!(
            self.ys.as_str(),
            "" | Self::XY_EXAMPLE | Self::POLAR_EXAMPLE | Self::SURFACE_EXAMPLE
                | Self::BAR_EXAMPLE | Self::VECTOR_EXAMPLE
        );
        let uses_surface_grid = |kind: PlotKind| kind.orbits() || kind == PlotKind::Contour;

        if untouched {
            self.ys = defaults.ys;
            self.x = defaults.x;
            self.xmin = defaults.xmin;
            self.xmax = defaults.xmax;
            self.y = defaults.y;
            self.ymin = defaults.ymin;
            self.ymax = defaults.ymax;
        } else if !(uses_surface_grid(self.effective_kind()) && uses_surface_grid(new_kind)) {
            for (field, default) in [
                (&mut self.x, defaults.x),
                (&mut self.xmin, defaults.xmin),
                (&mut self.xmax, defaults.xmax),
            ] {
                if field.is_empty() {
                    *field = default;
                }
            }
            if uses_surface_grid(new_kind) || new_kind == PlotKind::VectorField {
                for (field, default) in [
                    (&mut self.y, defaults.y),
                    (&mut self.ymin, defaults.ymin),
                    (&mut self.ymax, defaults.ymax),
                ] {
                    if field.is_empty() {
                        *field = default;
                    }
                }
            }
        }
        self.kind = new_kind;
        self.is_3d = new_kind.orbits();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Region {
    pub id: u64,
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot: Option<PlotSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_calc: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sheet {
    pub version: u32,
    #[serde(default = "default_decimals")]
    pub decimals: usize,
    pub regions: Vec<Region>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<SheetCache>,
}

fn default_decimals() -> usize {
    3
}

impl Default for Sheet {
    fn default() -> Self {
        Sheet { version: 1, decimals: 3, regions: vec![], cache: None }
    }
}

impl Sheet {
    fn reads_external_data(&self) -> bool {
        self.regions.iter().any(|region| match region.kind {
            Kind::Math => region.disable_calc != Some(true) && math::contains_file_read(&region.text),
            Kind::Plot => region.plot.as_ref().is_some_and(|plot| {
                [&plot.x, &plot.xmin, &plot.xmax, &plot.y, &plot.ymin, &plot.ymax]
                    .iter().any(|src| math::contains_file_read(src))
                    || (plot.ys.contains("READ") && split_top(&plot.ys, ';').iter()
                        .any(|src| math::contains_file_read(src)))
            }),
            Kind::Text | Kind::Image => false,
        })
    }

    /// Deterministic FNV-1a 64-bit hash of all fields that affect calculation results.
    pub fn content_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let feed = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x100000001b3);
            }
            *h ^= 0xff;
            *h = h.wrapping_mul(0x100000001b3);
        };
        feed(&mut h, &(self.decimals as u64).to_le_bytes());
        for r in self.ordered_regions() {
            feed(&mut h, &r.id.to_le_bytes());
            let kind_tag: u8 = match r.kind {
                Kind::Math => 1,
                Kind::Text => 2,
                Kind::Plot => 3,
                Kind::Image => 4,
            };
            feed(&mut h, &[kind_tag]);
            feed(&mut h, r.text.as_bytes());
            feed(&mut h, &[r.decimals.map(|d| d as u8).unwrap_or(255)]);
            feed(&mut h, &[r.disable_calc.unwrap_or(false) as u8]);
            if let Some(p) = &r.plot {
                feed(&mut h, p.x.as_bytes());
                feed(&mut h, p.ys.as_bytes());
                feed(&mut h, p.xmin.as_bytes());
                feed(&mut h, p.xmax.as_bytes());
                feed(&mut h, &[p.is_3d as u8, p.kind as u8]);
                feed(&mut h, p.y.as_bytes());
                feed(&mut h, p.ymin.as_bytes());
                feed(&mut h, p.ymax.as_bytes());
            }
        }
        h
    }

    pub fn next_id(&self) -> u64 {
        self.regions.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }
    pub fn add(&mut self, kind: Kind, x: f32, y: f32, text: &str) -> u64 {
        let id = self.next_id();
        let plot = if kind == Kind::Plot { Some(PlotSpec::default()) } else { None };
        self.regions.push(Region {
            id,
            kind,
            x,
            y,
            text: text.into(),
            plot,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        id
    }
    pub fn add_image(&mut self, x: f32, y: f32, spec: ImageSpec) -> u64 {
        let id = self.next_id();
        self.regions.push(Region {
            id,
            kind: Kind::Image,
            x,
            y,
            text: String::new(),
            plot: None,
            image: Some(spec),
            width: None,
            decimals: None,
            disable_calc: None,
        });
        id
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Region> {
        self.regions.iter_mut().find(|r| r.id == id)
    }
    pub fn get(&self, id: u64) -> Option<&Region> {
        self.regions.iter().find(|r| r.id == id)
    }
    /// Region ids in reading order: top to bottom, then left to right.
    pub fn order(&self) -> Vec<u64> {
        self.ordered_regions().map(|region| region.id).collect()
    }
    /// Regions in reading order, retaining their relative order at the same position.
    pub fn ordered_regions(&self) -> impl ExactSizeIterator<Item = &Region> {
        self.ordered_region_indices().into_iter().map(|index| &self.regions[index])
    }
    /// Vector indices for the reading order, for callers that also need to mutate the sheet.
    pub fn ordered_region_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..self.regions.len()).collect();
        indices.sort_by(|&a, &b| {
            let (a, b) = (&self.regions[a], &self.regions[b]);
            a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal).then(a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
        });

        if !self.regions.windows(2).all(|pair| pair[0].id < pair[1].id) {
            // Keep resolving repeated IDs to their first occurrence in older files.
            let mut first = HashMap::with_capacity(self.regions.len());
            for (index, region) in self.regions.iter().enumerate() {
                first.entry(region.id).or_insert(index);
            }
            for index in &mut indices {
                *index = first[&self.regions[*index].id];
            }
        }
        indices
    }
    /// The sheet as plain text, one region per line.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for r in self.ordered_regions() {
            match r.kind {
                Kind::Plot => {
                    let p = r.plot.clone().unwrap_or_default();
                    out.push_str(&format!("[plot of {} against {}]\n", p.ys, p.x));
                }
                Kind::Image => {
                    out.push_str("[image]\n");
                }
                _ => {
                    out.push_str(&r.text);
                    out.push('\n');
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Surface3d {
    pub rows: usize,
    pub cols: usize,
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    /// Row-major `rows * cols` heights `z[r * cols + c]`.
    pub zs: Vec<f64>,
    pub zmin: f64,
    pub zmax: f64,
    pub label: String,
    /// Per-vertex x / y (row-major `rows * cols`) for parametric surfaces `(X(u,v); Y(u,v); Z(u,v))`.
    /// `xs`/`ys` then only describe the (padded, equal-span) bounding box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub px: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub py: Option<Vec<f64>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VectorField2d {
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    pub us: Vec<f64>,
    pub vs: Vec<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlotData {
    pub series: Vec<(String, Vec<[f64; 2]>)>,
    pub surface: Option<Surface3d>,
    pub polar_series: Vec<(String, Vec<(f64, f64)>)>,
    pub vector_field: Option<VectorField2d>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedRegionResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Shown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sym_shown_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot: Option<PlotData>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SheetCache {
    pub hash: u64,
    pub results: HashMap<u64, CachedRegionResult>,
    #[serde(default)]
    pub vars: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trace_log: Vec<(String, String)>,
    #[serde(default)]
    pub millis: f64,
}

fn value_is_finite(v: &Value) -> bool {
    match v {
        Value::Num(x, d) => x.is_finite() && d.iter().all(|e| e.is_finite()),
        Value::Complex(re, im, d) => re.is_finite() && im.is_finite() && d.iter().all(|e| e.is_finite()),
        Value::Mat(m) => {
            m.dims.iter().all(|e| e.is_finite())
                && m.real_data().iter().all(|x| x.is_finite())
                && m.imag_data().as_ref().is_none_or(|im| im.iter().all(|x| x.is_finite()))
        }
        Value::Str(_) | Value::StrMat {..} => true,
    }
}

fn shown_is_finite(s: &Shown) -> bool {
    value_is_finite(&s.value) && s.unit.iter().all(|(_, p)| p.is_finite())
}

fn plot_is_finite(p: &PlotData) -> bool {
    p.series.iter().all(|(_, pts)| pts.iter().all(|[x, y]| x.is_finite() && y.is_finite()))
        && p.polar_series.iter().all(|(_, pts)| pts.iter().all(|(a, r)| a.is_finite() && r.is_finite()))
        && p.surface.as_ref().is_none_or(|s| {
            s.zmin.is_finite()
                && s.zmax.is_finite()
                && s.xs.iter().all(|v| v.is_finite())
                && s.ys.iter().all(|v| v.is_finite())
                && s.zs.iter().all(|v| v.is_finite())
        })
        && p.vector_field.as_ref().is_none_or(|v| {
            v.xs.iter().all(|x| x.is_finite())
                && v.ys.iter().all(|y| y.is_finite())
                && v.us.iter().all(|u| u.is_finite())
                && v.vs.iter().all(|w| w.is_finite())
        })
}

impl SheetCache {
    /// Build a JSON-safe cache snapshot from a freshly calculated `Calc`.
    /// Skip sheets that can read external files and results that contain non-finite floats.
    pub fn from_calc(sheet: &Sheet, calc: &Calc) -> Option<Self> {
        if sheet.reads_external_data() {
            return None;
        }
        let mut results = HashMap::with_capacity(calc.results.len());
        for (&id, res) in &calc.results {
            if let Some(s) = &res.shown && !shown_is_finite(s) {
                return None;
            }
            if let Some(p) = &res.plot && !plot_is_finite(p) {
                return None;
            }
            results.insert(
                id,
                CachedRegionResult {
                    error: res.error.clone(),
                    shown: res.shown.clone(),
                    sym_shown_text: res.sym_shown.as_ref().map(crate::symbolic::format_expr),
                    plot: res.plot.clone(),
                },
            );
        }
        Some(SheetCache {
            hash: sheet.content_hash(),
            results,
            vars: calc.vars.clone(),
            trace_log: calc.trace_log.clone(),
            millis: if calc.millis.is_finite() { calc.millis } else { 0.0 },
        })
    }

    /// Reconstruct `Calc` without re-evaluating math if the content hash matches.
    pub fn to_calc(&self, sheet: &Sheet) -> Option<Calc> {
        if self.hash != sheet.content_hash() || sheet.reads_external_data() {
            return None;
        }
        let mut results = HashMap::with_capacity(self.results.len());
        for r in &sheet.regions {
            if let Some(cached) = self.results.get(&r.id) {
                let stmt = if r.kind == Kind::Math && !r.text.trim().is_empty() {
                    math::parse_stmt(&r.text).ok()
                } else {
                    None
                };
                let sym_shown = match &cached.sym_shown_text {
                    Some(txt) => Some(math::parse_expr(txt).ok()?),
                    None => None,
                };
                results.insert(
                    r.id,
                    RegionResult {
                        stmt,
                        error: cached.error.clone(),
                        shown: cached.shown.clone(),
                        sym_shown,
                        plot: cached.plot.clone(),
                    },
                );
            }
        }
        Some(Calc {
            results,
            vars: self.vars.clone(),
            millis: self.millis,
            trace_log: self.trace_log.clone(),
        })
    }
}

#[derive(Default)]
pub struct RegionResult {
    pub stmt: Option<Stmt>,
    pub error: Option<String>,
    pub shown: Option<Shown>,
    pub sym_shown: Option<Expr>,
    pub plot: Option<PlotData>,
}

#[derive(Default)]
pub struct Calc {
    pub results: HashMap<u64, RegionResult>,
    /// Defined names in order, with a short text of their value.
    pub vars: Vec<(String, String)>,
    pub millis: f64,
    pub trace_log: Vec<(String, String)>,
}

pub(crate) fn trace_value(v: &Value) -> String {
    if let Value::Mat(m) = v && m.len() > 0 {
        let rows = (0..m.rows.min(6)).map(|r| {
            let mut line = (0..m.cols.min(8))
                .map(|c| math::fmt_complex(m.get(r,c), m.get_imag(r,c), 4))
                .collect::<Vec<_>>().join(", ");
            if m.cols > 8 { line.push_str(", …"); }
            line
        }).collect::<Vec<_>>().join("; ");
        return format!("[{rows}{}] {}", if m.rows > 6 { "; …" } else { "" },
            math::unit_parts_text(&math::unit_parts_for(&m.dims))).trim_end().into();
    }
    if let Value::Str(s) = v {
        let clipped: String = s.chars().take(512).collect();
        return math::quote_string(&clipped);
    }
    value_text(v, 4)
}

pub fn value_text(v: &Value, decimals: usize) -> String {
    let unit = math::unit_parts_text(&math::unit_parts_for(&v.dims()));
    let u = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    match v {
        Value::Num(x, _) => format!("{}{u}", math::fmt_num_text(*x, decimals)),
        Value::Complex(re, im, _) => format!("{}{u}", math::fmt_complex(*re, *im, decimals)),
        Value::Str(s) => math::quote_string(s),
        Value::StrMat {..} => v.string_matrix_text(),
        Value::Mat(m) => {
            if m.is_complex() {
                let rows = (0..m.rows).map(|r| {
                    (0..m.cols).map(|c| math::fmt_complex(m.get(r, c), m.get_imag(r, c), decimals))
                        .collect::<Vec<_>>().join(", ")
                }).collect::<Vec<_>>().join("; ");
                format!("[{rows}]{u}")
            } else if m.range {
                let n = m.len();
                let first = m.real_data().first().copied().unwrap_or(0.0);
                let last = m.real_data().last().copied().unwrap_or(0.0);
                format!("{} … {}{u} ({n} values)", math::fmt_num_text(first, decimals), math::fmt_num_text(last, decimals))
            } else {
                format!("{}×{} matrix{u}", m.rows, m.cols)
            }
        }
    }
}

/// Split `a; b; c` at top-level semicolons.
pub fn split_top(s: &str, sep: char) -> Vec<String> {
    let mut out = vec![];
    let mut depth = 0i32;
    let mut cur = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in s.chars() {
        if quoted {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        if c == sep && depth == 0 {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Parametric surface `X(u,v); Y(u,v); Z(u,v)`: `spec.x`/`spec.y` name the parameters,
/// `xmin..xmax` and `ymin..ymax` give their ranges. The box is made a cube so the shape isn't distorted.
fn plot_parametric_surface(spec: &PlotSpec, env: &Env, parts: &[String], data: &mut PlotData) {
    let bound = |src: &str, default: f64| {
        math::parse_expr(src).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(default)
    };
    let uname = if spec.x.trim().is_empty() { "u" } else { spec.x.trim() };
    let vname = if spec.y.trim().is_empty() { "v" } else { spec.y.trim() };
    let (ulo, uhi) = (bound(&spec.xmin, 0.0), bound(&spec.xmax, std::f64::consts::TAU));
    let (vlo, vhi) = (bound(&spec.ymin, -1.0), bound(&spec.ymax, 1.0));
    if uname == vname || !(ulo.is_finite() && uhi.is_finite() && vlo.is_finite() && vhi.is_finite()) {
        data.error = Some("Parametric surface needs two different parameters with finite ranges".into());
        return;
    }
    let mut exprs = Vec::with_capacity(3);
    for p in parts {
        match math::parse_expr(p) {
            Ok(e) => exprs.push(e),
            Err(err) => {
                data.error = Some(format!("{p}: {err}"));
                return;
            }
        }
    }
    let (nu, nv) = (96usize, 24usize);
    let (rows, cols) = (nv + 1, nu + 1);
    let mut local = env.clone();
    let (mut px, mut py, mut zs) = (Vec::with_capacity(rows * cols), Vec::with_capacity(rows * cols), Vec::with_capacity(rows * cols));
    let mut last_error = None;
    for j in 0..rows {
        let v = vlo + (vhi - vlo) * j as f64 / nv as f64;
        local.vars.insert(vname.to_string(), Binding::Val(Value::num(v)));
        for i in 0..cols {
            let u = ulo + (uhi - ulo) * i as f64 / nu as f64;
            local.vars.insert(uname.to_string(), Binding::Val(Value::num(u)));
            let mut f = |e: &Expr| math::eval(e, &local).and_then(|r| r.scalar()).unwrap_or_else(|err| {
                last_error = Some(err);
                f64::NAN
            });
            px.push(f(&exprs[0]));
            py.push(f(&exprs[1]));
            zs.push(f(&exprs[2]));
        }
    }
    let range = |v: &[f64]| {
        v.iter().filter(|x| x.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| (a.min(x), b.max(x)))
    };
    let (rx, ry, rz) = (range(&px), range(&py), range(&zs));
    if !(rx.0.is_finite() && ry.0.is_finite() && rz.0.is_finite()) {
        data.error = Some(last_error.unwrap_or_else(|| "no finite surface values".into()));
        return;
    }
    // Equal span on all axes (a cube), centred on each range.
    let half = [rx, ry, rz].iter().map(|r| (r.1 - r.0) / 2.0).fold(0.0, f64::max).max(1e-9) * 1.0001;
    let mid = |r: (f64, f64)| (r.0 + r.1) / 2.0;
    let axis = |r: (f64, f64), n: usize| -> Vec<f64> {
        (0..n).map(|k| mid(r) - half + 2.0 * half * k as f64 / (n - 1) as f64).collect()
    };
    data.surface = Some(Surface3d {
        rows,
        cols,
        xs: axis(rx, cols),
        ys: axis(ry, rows),
        zs,
        zmin: mid(rz) - half,
        zmax: mid(rz) + half,
        label: spec.ys.trim().to_string(),
        px: Some(px),
        py: Some(py),
    });
}

fn plot_data_3d(spec: &PlotSpec, env: &Env) -> PlotData {
    let mut data = PlotData::default();
    let zsrc = spec.ys.trim();
    if matches!(spec.effective_kind(), PlotKind::Surface3d | PlotKind::Scatter3d) {
        let parts = split_top(zsrc, ';');
        if parts.len() == 3 {
            plot_parametric_surface(spec, env, &parts, &mut data);
            return data;
        }
    }
    if zsrc.is_empty() {
        data.error = Some("Enter a matrix Z, function z_surf, or expression in x, y".into());
        return data;
    }

    let finish_surface = |rows: usize, cols: usize, xs: Vec<f64>, ys: Vec<f64>, zs: Vec<f64>, data: &mut PlotData| {
        let mut zmin = f64::INFINITY;
        let mut zmax = f64::NEG_INFINITY;
        let mut finite = 0usize;
        for &z in &zs {
            if z.is_finite() {
                zmin = zmin.min(z);
                zmax = zmax.max(z);
                finite += 1;
            }
        }
        if finite == 0 {
            data.error = Some(format!("{zsrc}: no finite surface values"));
            return;
        }
        if spec.effective_kind() == PlotKind::Bar3d {
            zmin = zmin.min(0.0);
            zmax = zmax.max(0.0);
        }
        if (zmax - zmin).abs() < 1e-12 {
            zmin -= 1.0;
            zmax += 1.0;
        }
        data.surface = Some(Surface3d { rows, cols, xs, ys, zs, zmin, zmax, label: zsrc.to_string(), px: None, py: None });
    };

    // 1) Bare 2-arg function identifier (e.g. `z_surf`), Mathcad 3D surface plot style.
    if let Some(func) = env.get_func(zsrc) {
        if func.params.len() == 2 {
            let xlo = math::parse_expr(&spec.xmin).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(-3.0);
            let xhi = math::parse_expr(&spec.xmax).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(3.0);
            let ylo = math::parse_expr(&spec.ymin).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(-3.0);
            let yhi = math::parse_expr(&spec.ymax).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(3.0);
            let n = 24usize;
            let xs: Vec<f64> = (0..=n).map(|k| xlo + (xhi - xlo) * k as f64 / n as f64).collect();
            let ys: Vec<f64> = (0..=n).map(|k| ylo + (yhi - ylo) * k as f64 / n as f64).collect();
            let mut zs = Vec::with_capacity((n + 1) * (n + 1));
            let mut fe = Env::child_of(func.env.clone(), env.trace_log.clone());
            fe.funcs.insert(zsrc.to_string(), func.clone());
            for &yv in &ys {
                fe.vars.insert(func.params[1].clone(), Binding::Val(Value::num(yv)));
                for &xv in &xs {
                    fe.vars.insert(func.params[0].clone(), Binding::Val(Value::num(xv)));
                    let zv = math::eval(&func.body, &fe).and_then(|v| v.scalar()).unwrap_or(f64::NAN);
                    zs.push(zv);
                }
            }
            finish_surface(ys.len(), xs.len(), xs, ys, zs, &mut data);
            return data;
        }
    }

    // 2) Matrix expression (e.g. `Z_mat` or `M`), rows x cols >= 2x2.
    if let Ok(expr) = math::parse_expr(zsrc) {
        if let Ok(Value::Mat(m)) = math::eval(&expr, env) {
            if m.rows >= 2 && m.cols >= 2 {
                if m.is_complex() {
                    data.error = Some("Plot requires real matrix values".into());
                    return data;
                }
                let origin = env.origin();
                let xs: Vec<f64> = (0..m.cols).map(|c| origin + c as f64).collect();
                let ys: Vec<f64> = (0..m.rows).map(|r| origin + r as f64).collect();
                finish_surface(m.rows, m.cols, xs, ys, m.real_data(), &mut data);
                return data;
            }
        }

        // 3) Expression in (spec.x, spec.y) defaulting to ("x", "y").
        let xname = if spec.x.trim().is_empty() { "x" } else { spec.x.trim() };
        let yname = if spec.y.trim().is_empty() { "y" } else { spec.y.trim() };
        let xlo = math::parse_expr(&spec.xmin).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(-3.0);
        let xhi = math::parse_expr(&spec.xmax).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(3.0);
        let ylo = math::parse_expr(&spec.ymin).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(-3.0);
        let yhi = math::parse_expr(&spec.ymax).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar()).unwrap_or(3.0);
        let n = 24usize;
        let xs: Vec<f64> = (0..=n).map(|k| xlo + (xhi - xlo) * k as f64 / n as f64).collect();
        let ys: Vec<f64> = (0..=n).map(|k| ylo + (yhi - ylo) * k as f64 / n as f64).collect();
        let mut zs = Vec::with_capacity((n + 1) * (n + 1));
        let mut local = env.clone();
        for &yv in &ys {
            local.vars.insert(yname.to_string(), Binding::Val(Value::num(yv)));
            for &xv in &xs {
                local.vars.insert(xname.to_string(), Binding::Val(Value::num(xv)));
                let zv = math::eval(&expr, &local).and_then(|v| v.scalar()).unwrap_or(f64::NAN);
                zs.push(zv);
            }
        }
        finish_surface(ys.len(), xs.len(), xs, ys, zs, &mut data);
    } else if let Err(err) = math::parse_expr(zsrc) {
        data.error = Some(format!("{zsrc}: {err}"));
    }
    data
}

fn sample_axis(var: &str, a: &str, b: &str, n: usize, env: &Env) -> Result<(String, Vec<f64>), String> {
    let Expr::Var(name) = math::parse_expr(var.trim())? else {
        return Err("Plot axis must be a variable name".into());
    };
    let bound = |src| math::parse_expr(src).and_then(|e| math::eval(&e, env)).and_then(|v| v.scalar());
    let (a, b) = (bound(a)?, bound(b)?);
    if !(b - a).is_finite() || a == b {
        return Err("Plot limits must be distinct finite numbers".into());
    }
    let points = (0..n).map(|i| {
        let t = i as f64 / (n - 1) as f64;
        (1.0 - t) * a + t * b
    }).collect();
    Ok((name, points))
}

fn plot_polar(spec: &PlotSpec, env: &Env, data: &mut PlotData) -> Result<(), String> {
    let (angle, angles) = sample_axis(&spec.x, &spec.xmin, &spec.xmax, 240, env)?;
    let mut local = env.clone();
    for label in split_top(&spec.ys, ';') {
        let expr = match math::parse_expr(&label) {
            Ok(expr) => expr,
            Err(error) => {
                data.error = Some(format!("{label}: {error}"));
                continue;
            }
        };
        let mut last_error = None;
        let points: Vec<_> = angles.iter().map(|&theta| {
            local.vars.insert(angle.clone(), Binding::Val(Value::num(theta)));
            let radius = math::eval(&expr, &local).and_then(|v| v.scalar()).unwrap_or_else(|error| {
                last_error = Some(error);
                f64::NAN
            });
            (theta, radius)
        }).collect();
        if points.iter().any(|(_, r)| r.is_finite()) {
            data.polar_series.push((label, points));
        } else {
            data.error = Some(format!("{label}: {}", last_error.as_deref().unwrap_or("no finite radii")));
        }
    }
    Ok(())
}

fn plot_vector_field(spec: &PlotSpec, env: &Env) -> Result<VectorField2d, String> {
    let (x, xs) = sample_axis(&spec.x, &spec.xmin, &spec.xmax, 13, env)?;
    let (y, ys) = sample_axis(&spec.y, &spec.ymin, &spec.ymax, 13, env)?;
    if x == y {
        return Err("Vector field axes must use different variable names".into());
    }
    let components = split_top(&spec.ys, ';');
    let [u, v] = components.as_slice() else {
        return Err("Enter two vector components separated by ;".into());
    };
    let (u, v) = (math::parse_expr(u)?, math::parse_expr(v)?);
    let mut local = env.clone();
    let mut us = Vec::with_capacity(xs.len() * ys.len());
    let mut vs = Vec::with_capacity(us.capacity());
    let mut last_error = None;
    for &yv in &ys {
        local.vars.insert(y.clone(), Binding::Val(Value::num(yv)));
        for &xv in &xs {
            local.vars.insert(x.clone(), Binding::Val(Value::num(xv)));
            let mut sample = |e| math::eval(e, &local).and_then(|v| v.scalar()).unwrap_or_else(|error| {
                last_error = Some(error);
                f64::NAN
            });
            us.push(sample(&u));
            vs.push(sample(&v));
        }
    }
    if !us.iter().zip(&vs).any(|(&u, &v)| u.is_finite() && v.is_finite()) {
        return Err(last_error.unwrap_or_else(|| "No finite vectors".into()));
    }
    Ok(VectorField2d { xs, ys, us, vs })
}

pub(crate) fn plot_data(spec: &PlotSpec, env: &Env) -> PlotData {
    let mut data = PlotData::default();
    match spec.effective_kind() {
        PlotKind::Surface3d | PlotKind::Contour | PlotKind::Scatter3d | PlotKind::Bar3d => return plot_data_3d(spec, env),
        PlotKind::Polar => {
            if let Err(error) = plot_polar(spec, env, &mut data) { data.error = Some(error); }
            return data;
        }
        PlotKind::VectorField => {
            match plot_vector_field(spec, env) {
                Ok(field) => data.vector_field = Some(field),
                Err(error) => data.error = Some(error),
            }
            return data;
        }
        PlotKind::Xy => {}
    }
    let xs_src = spec.x.trim();
    let mut env = env.clone();
    // The x values: an existing range/vector, or a free variable swept between the limits.
    let xvals: Vec<f64> = match math::parse_expr(xs_src).and_then(|e| {
        let free = matches!(&e, Expr::Var(n) if !env.vars.contains_key(n));
        Ok((e, free))
    }) {
        Ok((Expr::Var(name), true)) => {
            let lo = math::parse_expr(&spec.xmin).and_then(|e| math::eval(&e, &env)).and_then(|v| v.scalar()).unwrap_or(-10.0);
            let hi = math::parse_expr(&spec.xmax).and_then(|e| math::eval(&e, &env)).and_then(|v| v.scalar()).unwrap_or(10.0);
            let n = 200;
            let xs: Vec<f64> = (0..=n).map(|k| lo + (hi - lo) * k as f64 / n as f64).collect();
            env.vars.insert(
                name.clone(),
                Binding::Val(Value::Mat(math::Matrix::real_with_range(xs.len(), 1, xs.clone(), math::NODIM, true))),
            );
            xs
        }
        Ok((e, _)) => match math::eval(&e, &env).and_then(|v| v.real_vec()) {
            Ok(v) => v,
            Err(err) => {
                data.error = Some(format!("x axis: {err}"));
                return data;
            }
        },
        Err(err) => {
            data.error = Some(format!("x axis: {err}"));
            return data;
        }
    };
    let xvar = match math::parse_expr(xs_src) {
        Ok(Expr::Var(n)) => Some(n),
        _ => None,
    };
    for ysrc in split_top(&spec.ys, ';') {
        let pts = match math::parse_expr(&ysrc) {
            Ok(e) => {
                let whole = math::eval(&e, &env).and_then(|v| v.real_vec()).ok();
                let ys = match whole {
                    Some(ys) if ys.len() == xvals.len() => Ok(ys),
                    Some(ys) if ys.len() == 1 => Ok(vec![ys[0]; xvals.len()]),
                    _ => {
                        // Evaluate point by point, leaving NaN gaps where a piecewise branch is undefined.
                        let mut ys = Vec::with_capacity(xvals.len());
                        let mut local = env.clone();
                        let mut last_err = None;
                        let mut finite_count = 0usize;
                        for x in &xvals {
                            if let Some(n) = &xvar {
                                local.vars.insert(n.clone(), Binding::Val(Value::num(*x)));
                            }
                            match math::eval(&e, &local).and_then(|v| v.scalar()) {
                                Ok(y) => {
                                    if y.is_finite() {
                                        finite_count += 1;
                                    }
                                    ys.push(y);
                                }
                                Err(e2) => {
                                    last_err = Some(e2);
                                    ys.push(f64::NAN);
                                }
                            }
                        }
                        if finite_count > 0 {
                            Ok(ys)
                        } else {
                            Err(last_err.unwrap_or_else(|| "no valid points to plot".into()))
                        }
                    }
                };
                ys.map(|ys| xvals.iter().zip(ys).map(|(x, y)| [*x, y]).collect::<Vec<_>>())
            }
            Err(e) => Err(e),
        };
        match pts {
            Ok(p) => data.series.push((ysrc.clone(), p)),
            Err(e) => {
                data.error = Some(format!("{ysrc}: {e}"));
            }
        }
    }
    data
}

fn eval_index_define(name: &str, indices: &[Expr], expr: &Expr, env: &mut Env) -> Result<Value, String> {
    // Shared range binding also covers compound indices and program assignments.
    math::assign_index(name, indices, expr, env)
}

/// Run every region in reading order and collect results.
pub fn calculate(sheet: &Sheet) -> Calc {
    calculate_in_dir(sheet, None)
}

pub fn calculate_in_dir(sheet: &Sheet, base_dir: Option<std::path::PathBuf>) -> Calc {
    calculate_to(sheet, base_dir, None)
}

pub fn calculate_to(sheet: &Sheet, base_dir: Option<std::path::PathBuf>, until: Option<u64>) -> Calc {
    calculate_regions(sheet, base_dir, until, false)
}

/// Refresh a worksheet loaded from disk, without replaying file writes when refreshing external inputs.
pub fn calculate_after_load(sheet: &Sheet, base_dir: Option<std::path::PathBuf>) -> Calc {
    calculate_regions(sheet, base_dir, None, sheet.reads_external_data())
}

fn calculate_regions(
    sheet: &Sheet,
    base_dir: Option<std::path::PathBuf>,
    until: Option<u64>,
    file_writes_disabled: bool,
) -> Calc {
    let start = std::time::Instant::now();
    let mut env = Env::standard();
    env.base_dir = base_dir;
    env.file_writes_disabled = file_writes_disabled;
    let mut calc = Calc::default();
    let has_symbolic_regions = sheet.regions.iter().any(|r| r.kind == Kind::Math
        && (r.text.contains("->") || r.text.contains('→'))
        && matches!(math::parse_stmt(&r.text), Ok(Stmt::SymEval { .. })));
    for r in sheet.ordered_regions() {
        let id = r.id;
        let mut res = RegionResult::default();
        match r.kind {
            Kind::Text | Kind::Image => {}
            Kind::Plot => {
                let spec = r.plot.clone().unwrap_or_default();
                res.plot = Some(plot_data(&spec, &env));
            }
            Kind::Math => {
                if r.disable_calc == Some(true) {
                    res.stmt = math::parse_stmt(&r.text).ok();
                } else {
                    match math::parse_stmt(&r.text) {
                        Err(e) => res.error = Some(e),
                        Ok(stmt) => {
                            let dec = r.decimals.unwrap_or(sheet.decimals);
                            match &stmt {
                                Stmt::MultiDefine { names, expr, show, unit } => {
                                    if let Some(result) = math::bind_odesolve_multi(names, expr, &mut env) {
                                        match result {
                                            Ok(signature) => calc.vars.push((signature, "function".into())),
                                            Err(e) => res.error = Some(e),
                                        }
                                    } else {
                                        let value = math::eval(expr, &env);
                                        match value {
                                            Ok(math::Value::Mat(m)) if (m.rows == 1 || m.cols == 1) && m.len() == names.len() => {
                                                let v = math::Value::Mat(m.clone());
                                                if *show {
                                                    let parsed_unit = unit.as_deref().map(math::parse_expr).transpose();
                                                    match parsed_unit.and_then(|u| math::display_value(&v, u.as_ref().map(|u| (u, &env)))) {
                                                        Ok(s) => res.shown = Some(s), Err(e) => res.error = Some(e),
                                                    }
                                                }
                                                for (i, name) in names.iter().enumerate() {
                                                    let scalar = if m.is_complex() { math::Value::complex(m.get(i / m.cols, i % m.cols), m.get_imag(i / m.cols, i % m.cols), m.dims) } else { math::Value::Num(m.real_data()[i], m.dims) };
                                                    calc.vars.push((name.clone(), value_text(&scalar, dec)));
                                                    env.symbolic_defs.remove(name);
                                                    env.vars.insert(name.clone(), Binding::Val(scalar));
                                                }
                                            }
                                            Ok(_) => res.error = Some("destructuring requires a vector matching the number of names".into()),
                                            Err(e) => res.error = Some(e),
                                        }
                                    }
                                    if math::contains_solve_call(expr) { env.solve_constraints = None; }
                                }
                                Stmt::Define { name, expr, show, unit } => {
                                    env.symbolic_defs.remove(name);
                                    if let Some(result) = math::bind_odesolve(name, expr, &mut env) {
                                        match result {
                                            Ok(signature) => calc.vars.push((signature, "function".into())),
                                            Err(e) => res.error = Some(e),
                                        }
                                    } else {
                                        match math::eval(expr, &env) {
                                            Ok(v) => {
                                                calc.vars.push((name.clone(), value_text(&v, dec)));
                                                if *show {
                                                    match math::display_value(&v, unit.as_ref().map(|u| (u, &env))) {
                                                        Ok(s) => res.shown = Some(s),
                                                        Err(e) => res.error = Some(e),
                                                    }
                                                }
                                                if has_symbolic_regions && math::is_dimless(&v.dims())
                                                    && let Some(exact) = crate::symbolic::exact_definition(expr, &env)
                                                {
                                                    env.symbolic_defs.insert(name.clone(), exact);
                                                }
                                                env.vars.insert(name.clone(), Binding::Val(v));
                                            }
                                            Err(e) => {
                                                if has_symbolic_regions && !*show && e.ends_with(" is not defined")
                                                    && crate::symbolic::can_define_symbolically(expr)
                                                    && !env.vars.contains_key(name)
                                                {
                                                    calc.vars.push((name.clone(), crate::symbolic::format_expr(expr)));
                                                    env.symbolic_defs.insert(name.clone(), expr.clone());
                                                } else {
                                                    res.error = Some(e);
                                                }
                                            }
                                        }
                                    }
                                    if math::contains_solve_call(expr) {
                                        env.solve_constraints = None;
                                    }
                                }
                                Stmt::IndexDefine { name, indices, expr, show, unit } => {
                                    match eval_index_define(name, indices, expr, &mut env) {
                                        Ok(v) => {
                                            env.symbolic_defs.remove(name);
                                            calc.vars.push((name.clone(), value_text(&v, dec)));
                                            if *show {
                                                let is_scalar_idx = indices
                                                    .iter()
                                                    .all(|ix| matches!(math::eval(ix, &env), Ok(math::Value::Num(..))));
                                                let display_v = if is_scalar_idx {
                                                    math::eval(
                                                        &Expr::Index(Box::new(Expr::Var(name.clone())), indices.clone()),
                                                        &env,
                                                    )
                                                    .unwrap_or_else(|_| v.clone())
                                                } else {
                                                    v.clone()
                                                };
                                                match math::display_value(&display_v, unit.as_ref().map(|u| (u, &env))) {
                                                    Ok(s) => res.shown = Some(s),
                                                    Err(e) => res.error = Some(e),
                                                }
                                            }
                                        }
                                        Err(e) => res.error = Some(e),
                                    }
                                    if math::contains_solve_call(expr) {
                                        env.solve_constraints = None;
                                    }
                                }
                                Stmt::Func { name, params, expr } => {
                                    calc.vars.push((format!("{name}({})", params.join(", ")), "function".into()));
                                    env.funcs.insert(
                                        name.clone(),
                                        Arc::new(UserFunc::new_named(name.clone(), params.clone(), expr.clone(), &env)),
                                    );
                                    if math::contains_solve_call(expr) {
                                        env.solve_constraints = None;
                                    }
                                }
                                Stmt::Eval { expr, unit } => {
                                    match math::eval(expr, &env) {
                                        Ok(v) => match math::display_value(&v, unit.as_ref().map(|u| (u, &env))) {
                                            Ok(s) => res.shown = Some(s),
                                            Err(e) => res.error = Some(e),
                                        },
                                        Err(e) => res.error = Some(e),
                                    }
                                    if math::contains_solve_call(expr) {
                                        env.solve_constraints = None;
                                    }
                                }
                                Stmt::SymEval { expr, modifiers } => {
                                    match crate::symbolic::eval_symbolic(expr, modifiers, &env) {
                                        Ok(expr) => res.sym_shown = Some(expr),
                                        Err(error) => res.error = Some(error),
                                    }
                                }
                                Stmt::Bare(expr) => {
                                    if matches!(expr, Expr::Var(n) if n == "Given") {
                                        env.solve_constraints = Some(vec![]);
                                    } else if let Some(constraints) = &mut env.solve_constraints {
                                        if math::contains_solve_call(expr) {
                                            if let Err(e) = math::eval(expr, &env) {
                                                res.error = Some(e);
                                            }
                                            env.solve_constraints = None;
                                        } else {
                                            constraints.push(expr.clone());
                                        }
                                    } else if matches!(expr, Expr::Call(name, _) if matches!(name.as_str(), "Seed" | "trace" | "pause") && env.get_func(name).is_none()) {
                                        if let Err(e) = math::eval(expr, &env) {
                                            res.error = Some(e);
                                        }
                                    }
                                }
                            }
                            res.stmt = Some(stmt);
                        }
                    }
                }
            }
        }
        calc.results.insert(id, res);
        if until == Some(id) { break; }
    }
    calc.trace_log = std::mem::take(&mut *env.trace_log.lock().unwrap_or_else(|e| e.into_inner()));
    calc.millis = start.elapsed().as_secs_f64() * 1000.0;
    calc
}

#[cfg(test)]
mod tests {
    #[test]
    fn trace_and_pause_survive_programs_and_start_fresh_each_pass() {
        use super::*;
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 20.0, 20.0, "F(q) := prog(a <- trace(\"start\", q); pause(\"check\", a+1))");
        let output = sheet.add(Kind::Math, 20.0, 75.0, "F(41) =");
        for _ in 0..2 {
            let calc = calculate(&sheet);
            assert_eq!(calc.trace_log, [("start".into(), "41".into()), ("[PAUSE] check".into(), "42".into())]);
            assert_eq!(calc.results[&output].shown.as_ref().unwrap().value.scalar().unwrap(), 42.0);
        }
    }

    #[test]
    fn plot_switch_kind_preserves_custom_expr_and_updates_defaults() {
        let mut custom = PlotSpec {
            ys: "x^2 + 1".into(),
            x: String::new(),
            xmin: "-2".into(),
            xmax: String::new(),
            y: String::new(),
            ymin: "-8".into(),
            ymax: String::new(),
            w: 420.0,
            h: 300.0,
            yaw: 1.0,
            pitch: 0.25,
            preview_png_b64: Some("preview".into()),
            xmcd_item_b64: Some("source".into()),
            xmcd_item_encoding: Some("encoding".into()),
            ..PlotSpec::default()
        };

        for kind in [PlotKind::Polar, PlotKind::Contour, PlotKind::Surface3d, PlotKind::Bar3d] {
            custom.switch_kind(kind);
            assert_eq!(custom.ys, "x^2 + 1");
            assert_eq!((custom.x.as_str(), custom.xmin.as_str(), custom.xmax.as_str()), ("θ", "-2", "2π"));
            assert_eq!((custom.kind, custom.is_3d), (kind, kind.orbits()));
            if kind == PlotKind::Contour {
                assert_eq!((custom.y.as_str(), custom.ymin.as_str(), custom.ymax.as_str()), ("y", "-8", "3"));
                custom.ymax.clear();
            } else if kind.orbits() {
                assert_eq!((custom.y.as_str(), custom.ymin.as_str(), custom.ymax.as_str()), ("y", "-8", ""));
            }
        }
        assert_eq!((custom.w, custom.h, custom.yaw, custom.pitch), (420.0, 300.0, 1.0, 0.25));
        assert_eq!(custom.preview_png_b64.as_deref(), Some("preview"));
        assert_eq!(custom.xmcd_item_b64.as_deref(), Some("source"));
        assert_eq!(custom.xmcd_item_encoding.as_deref(), Some("encoding"));

        let mut polar = PlotSpec { yaw: 1.0, ..PlotSpec::default() };
        polar.switch_kind(PlotKind::Polar);
        assert_eq!(polar.ys, "1 + cos(θ)");
        assert_eq!((polar.x.as_str(), polar.xmin.as_str(), polar.xmax.as_str()), ("θ", "0", "2π"));
        assert_eq!(polar.yaw, 1.0);
        let mut vector = PlotSpec::default();
        vector.switch_kind(PlotKind::VectorField);
        assert_eq!(vector.ys, "-y; x");
        vector.switch_kind(PlotKind::Bar3d);
        assert_eq!(vector.ys, PlotSpec::default_bar3d().ys);
        vector.switch_kind(PlotKind::Xy);
        assert_eq!(vector.ys, "sin(x)");
    }

    #[test]
    fn plot_kinds_round_trip_and_keep_legacy_defaults() {
        let legacy = r#"{"x":"x","ys":"x+y","w":400,"h":280,"is_3d":true}"#;
        let legacy: PlotSpec = serde_json::from_str(legacy).unwrap();
        assert_eq!(legacy.effective_kind(), PlotKind::Surface3d);
        let legacy_xy: PlotSpec = serde_json::from_str(r#"{"x":"x","ys":"x","w":380,"h":240}"#).unwrap();
        assert_eq!(legacy_xy.effective_kind(), PlotKind::Xy);
        for spec in [
            PlotSpec::default_polar(), PlotSpec::default_contour(), PlotSpec::default_scatter3d(),
            PlotSpec::default_bar3d(), PlotSpec::default_vector_field(),
        ] {
            let restored: PlotSpec = serde_json::from_str(&serde_json::to_string(&spec).unwrap()).unwrap();
            assert_eq!(restored.effective_kind(), spec.effective_kind());
        }
    }

    #[test]
    fn polar_and_vector_field_use_the_requested_grid() {
        let mut env = Env::standard();
        env.vars.insert("θ".into(), Binding::Val(Value::num(10.0)));
        let polar = plot_data(&PlotSpec {
            ys: "1 + cos(θ); sin(θ)".into(), ..PlotSpec::default_polar()
        }, &env);
        assert!(polar.error.is_none());
        assert_eq!(polar.polar_series.len(), 2);
        for (_, curve) in &polar.polar_series {
            assert_eq!(curve.len(), 240);
            assert_eq!(curve[0].0, 0.0);
            assert_eq!(curve[239].0, std::f64::consts::TAU);
        }
        assert_eq!(polar.polar_series[0].1[0].1, 2.0);
        let field = plot_data(&PlotSpec::default_vector_field(), &env).vector_field.unwrap();
        assert_eq!((field.xs.len(), field.ys.len()), (13, 13));
        assert_eq!((field.us.len(), field.vs.len()), (169, 169));
        assert_eq!((field.us[0], field.vs[0]), (3.0, -3.0));
        assert_eq!((field.us[84], field.vs[84]), (0.0, 0.0));
        assert_eq!((field.us[168], field.vs[168]), (-3.0, 3.0));
    }

    #[test]
    fn surface_grid_is_shared_by_contour_scatter_and_bars() {
        let mut env = Env::standard();
        env.vars.insert("ORIGIN".into(), Binding::Val(Value::num(1.0)));
        env.funcs.insert("f".into(), Arc::new(UserFunc::new(
            vec!["a".into(), "b".into()], math::parse_expr("a - b").unwrap(), &env,
        )));
        let contour = plot_data(&PlotSpec { ys: "x + y".into(), ..PlotSpec::default_contour() }, &env).surface.unwrap();
        assert_eq!((contour.rows, contour.cols), (25, 25));
        assert_eq!((contour.zmin, contour.zmax), (-6.0, 6.0));
        let scatter = plot_data(&PlotSpec { ys: "f".into(), ..PlotSpec::default_scatter3d() }, &env).surface.unwrap();
        assert_eq!((scatter.rows, scatter.cols), (25, 25));
        assert_eq!(scatter.zs[24], 6.0);
        let bar = plot_data(&PlotSpec { ys: "[2,3;4,5]".into(), ..PlotSpec::default_bar3d() }, &env).surface.unwrap();
        assert_eq!(bar.xs, [1.0, 2.0]);
        assert_eq!(bar.ys, [1.0, 2.0]);
        assert_eq!(bar.zs, [2.0, 3.0, 4.0, 5.0]);
        assert_eq!((bar.zmin, bar.zmax), (0.0, 5.0));
    }

    use super::*;

    #[test]
    fn ordered_regions_preserve_reading_order_and_cache_hashes() {
        let mut sheet = Sheet::default();
        let bottom = sheet.add(Kind::Text, 5.0, 20.0, "bottom");
        let eval = sheet.add(Kind::Math, 20.0, 10.0, "a + 2 =");
        let define = sheet.add(Kind::Math, 10.0, 10.0, "a := 5");
        let tied = sheet.add(Kind::Text, 20.0, 10.0, "tied");
        let plot = sheet.add(Kind::Plot, 5.0, 30.0, "");

        assert_eq!(sheet.order(), [define, eval, tied, bottom, plot]);
        assert_eq!(sheet.content_hash(), 0xa9e27b725c7a4a8c);
        let calc = calculate_to(&sheet, None, Some(eval));
        assert_eq!(calc.results[&eval].shown.as_ref().unwrap().value.scalar().unwrap(), 7.0);
        assert!(!calc.results.contains_key(&tied));

        let duplicate = sheet.add(Kind::Text, 2.0, 0.0, "duplicate ID");
        sheet.get_mut(duplicate).unwrap().id = bottom;
        assert_eq!(sheet.order(), [bottom, define, eval, tied, bottom, plot]);
        assert_eq!(sheet.content_hash(), 0xbb2195eacbc5334c);
        assert_eq!(sheet.to_text(), "bottom\na := 5\na + 2 =\ntied\nbottom\n[plot of sin(x) against x]\n");
    }

    #[test]
    fn plot_piecewise_program_with_gaps() {
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 40.0, 20.0, "f(x) := prog(if(x > 0 && x < 2, x^2))");
        let pid = sheet.add(Kind::Plot, 40.0, 80.0, "");
        sheet.get_mut(pid).unwrap().plot = Some(PlotSpec {
            x: "x".into(),
            ys: "f(x)".into(),
            xmin: "-10".into(),
            xmax: "10".into(),
            ..PlotSpec::default()
        });
        let calc = calculate(&sheet);
        let pdata = calc.results.get(&pid).and_then(|r| r.plot.as_ref()).expect("plot data");
        assert!(pdata.error.is_none(), "unexpected plot error: {:?}", pdata.error);
        assert_eq!(pdata.series.len(), 1);
        let pts = &pdata.series[0].1;
        assert!(pts.iter().any(|[_, y]| y.is_finite() && *y > 0.0));
        assert!(pts.iter().any(|[_, y]| y.is_nan()));
    }

    #[test]
    fn matrix_column_range_respects_origin() {
        let mut sheet = Sheet::default();
        for (i, text) in ["ORIGIN := 1", "M := [10, 20; 30, 40]", "j := 1..2"].iter().enumerate() {
            sheet.add(Kind::Math, 0.0, i as f32 * 30.0, text);
        }
        let q = sheet.add(Kind::Math, 0.0, 100.0, "M[2, j] =");
        let calc = calculate(&sheet);
        assert!(calc.results[&q].error.is_none(), "{:?}", calc.results[&q].error);
        assert_eq!(calc.results[&q].shown.as_ref().unwrap().value.to_vec(), vec![30., 40.]);
    }

    #[test]
    fn compound_range_indices() {
        let mut sheet = Sheet::default();
        for (i, text) in ["k := 0..2", "delay := 2", "x1 := [10; 20; 30]",
            "x1d[k + delay] := x1[k]", "j := 1..2", "M[k + 1, j - 1] := x1[k] + j",
            "D[k, k] := k + 1"].iter().enumerate() {
            sheet.add(Kind::Math, 0.0, i as f32 * 30.0, text);
        }
        let q = sheet.add(Kind::Math, 0.0, 300.0, "x1d =");
        let m = sheet.add(Kind::Math, 0.0, 330.0, "M[3, 1] =");
        let d = sheet.add(Kind::Math, 0.0, 360.0, "D[1, 0] =");
        let calc = calculate(&sheet);
        for result in calc.results.values() { assert!(result.error.is_none(), "{:?}", result.error); }
        assert_eq!(calc.results[&q].shown.as_ref().unwrap().value.to_vec(), vec![0., 0., 10., 20., 30.]);
        assert_eq!(calc.results[&m].shown.as_ref().unwrap().value.scalar().unwrap(), 32.);
        assert_eq!(calc.results[&d].shown.as_ref().unwrap().value.scalar().unwrap(), 0.);
    }

    #[test]
    fn index_define_over_range_and_2d() {
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 40.0, 20.0, "i := 0..3");
        let id_v = sheet.add(Kind::Math, 40.0, 50.0, "v[i] := 10 + 2 * i =");
        let id_q = sheet.add(Kind::Math, 40.0, 80.0, "v[i] =");
        sheet.add(Kind::Math, 40.0, 110.0, "M[0, 1] := 7");
        let id_m = sheet.add(Kind::Math, 40.0, 140.0, "M[0, 1] =");

        let calc = calculate(&sheet);
        let rv = calc.results.get(&id_v).unwrap();
        assert!(rv.error.is_none(), "{:?}", rv.error);
        let rq = calc.results.get(&id_q).unwrap();
        assert!(rq.error.is_none(), "{:?}", rq.error);
        assert_eq!(rq.shown.as_ref().unwrap().value.to_vec(), vec![10.0, 12.0, 14.0, 16.0]);
        let rm = calc.results.get(&id_m).unwrap();
        assert_eq!(rm.shown.as_ref().unwrap().value.scalar().unwrap(), 7.0);
    }

    #[test]
    fn sheet_cache_roundtrip_and_invalidation() {
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 40.0, 20.0, "a := 7");
        let id_b = sheet.add(Kind::Math, 40.0, 50.0, "b := a * 6 =");
        let id_sym = sheet.add(Kind::Math, 40.0, 80.0, "(x + 1)^2 -> expand");
        let calc = calculate(&sheet);
        sheet.cache = SheetCache::from_calc(&sheet, &calc);
        assert!(sheet.cache.is_some());

        let json = serde_json::to_string(&sheet).unwrap();
        let loaded: Sheet = serde_json::from_str(&json).unwrap();
        let hydrated = loaded.cache.as_ref().and_then(|c| c.to_calc(&loaded)).expect("cache hit");
        assert_eq!(hydrated.results.get(&id_b).unwrap().shown.as_ref().unwrap().value.scalar().unwrap(), 42.0);
        assert!(hydrated.results.get(&id_sym).unwrap().sym_shown.is_some());
        assert!(hydrated.results.get(&id_b).unwrap().stmt.is_some());

        // Editing a formula invalidates the cache hash.
        let mut modified = loaded;
        modified.get_mut(id_b).unwrap().text = "b := a * 7 =".into();
        assert!(modified.cache.as_ref().and_then(|c| c.to_calc(&modified)).is_none());
    }

    #[test]
    fn saved_external_data_refreshes_without_replaying_file_writes() {
        use std::fs;

        let dir = std::env::temp_dir().join(format!("calcnote-external-data-cache-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("data.csv");
        let log = dir.join("log.prn");
        let worksheet = dir.join("external-data.calc");
        fs::write(&input, "1\n2\n").unwrap();
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 0.0, 0.0, "read_total(file) := sum(READCSV(file))");
        let read = sheet.add(Kind::Math, 0.0, 1.0, r#"read_total("data.csv") ="#);
        let write = sheet.add(Kind::Math, 0.0, 2.0, r#"APPENDPRN("log.prn", [1]) ="#);
        let total = |calc: &Calc| calc.results[&read].shown.as_ref().unwrap().value.scalar().unwrap();

        let original = calculate_in_dir(&sheet, Some(dir.clone()));
        assert_eq!(total(&original), 3.0);
        assert!(original.results[&write].error.is_none());
        assert!(SheetCache::from_calc(&sheet, &original).is_none());

        // Simulate a snapshot written by a version that cached external reads.
        let mut legacy = SheetCache::from_calc(&Sheet::default(), &original).unwrap();
        legacy.hash = sheet.content_hash();
        sheet.cache = Some(legacy);
        crate::vault::save(&worksheet, &sheet).unwrap();

        fs::write(&input, "4\n5\n").unwrap();
        let reopened = crate::vault::load(&worksheet).unwrap();
        assert!(reopened.cache.as_ref().unwrap().to_calc(&reopened).is_none());
        let original_log = fs::read(&log).unwrap();
        let refreshed = calculate_after_load(&reopened, Some(dir.clone()));
        assert_eq!(total(&refreshed), 9.0);
        assert!(refreshed.results[&write].error.as_deref().unwrap().contains("automatic refresh"));
        assert_eq!(fs::read(&log).unwrap(), original_log);

        let recalculated = calculate_in_dir(&reopened, Some(dir.clone()));
        assert_eq!(total(&recalculated), 9.0);
        assert!(recalculated.results[&write].error.is_none());
        assert!(fs::read(&log).unwrap().len() > original_log.len());

        for path in [input, log, worksheet] {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn cache_detection_distinguishes_file_reads_from_text() {
        let mut sheet = Sheet::default();
        sheet.add(Kind::Text, 0.0, 0.0, r#"READCSV("input.csv")"#);
        let quoted = sheet.add(Kind::Math, 0.0, 1.0, "\"READPRN(\" =");
        sheet.add(Kind::Math, 0.0, 2.0, "saved_READCSV(x) := x");
        let disabled = sheet.add(Kind::Math, 0.0, 3.0, r#"READ_IMAGE("image.bmp") ="#);
        sheet.get_mut(disabled).unwrap().disable_calc = Some(true);
        let plot = sheet.add(Kind::Plot, 0.0, 4.0, "");
        let calc = calculate(&sheet);
        assert!(calc.results[&quoted].error.is_none());
        let cache = SheetCache::from_calc(&sheet, &calc).unwrap();
        assert!(cache.to_calc(&sheet).is_some());

        sheet.get_mut(plot).unwrap().plot.as_mut().unwrap().ys =
            r#"#broken; sum(READFILE("data.csv", "csv"))"#.into();
        assert!(sheet.reads_external_data());
    }
}
