//! Mathcad Prime (`.mcdx`) ZIP+XML import.
//!
//! Reads the OPC ZIP container (`mathcad/worksheet.xml`, `mathcad/settings/*`,
//! `mathcad/_rels/worksheet.xml.rels`, `mathcad/xaml/*.XamlPackage`,
//! `mathcad/media/*`) and converts `worksheet50` / `math50` / XAML regions into
//! a CalcNote [`Sheet`].

use crate::model::{ImageSpec, Kind, PlotSpec, Region, Sheet};
use crate::xmcd::{XmlChild, XmlElem, base64_encode, emit_expr, parse_xml};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

/// Prime stores coordinates in 96-DPI pixels; M15 uses 72-pt (`* 0.75`), and
/// `xmcd.rs` scales M15 points by `1.25` -> `0.75 * 1.25 = 0.9375`.
const SCALE: f32 = 0.9375;

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Import a Mathcad Prime `.mcdx` byte buffer into a [`Sheet`].
pub fn import_mcdx_bytes(bytes: &[u8]) -> Result<Sheet, String> {
    let pkg = McdxPackage::from_bytes(bytes)?;
    import_package(&pkg)
}

/// Import a Mathcad Prime `.mcdx` file from disk into a [`Sheet`].
pub fn import_mcdx_file(path: &Path) -> Result<Sheet, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    import_mcdx_bytes(&bytes)
}

// ---------------------------------------------------------------------------
// ZIP package reader
// ---------------------------------------------------------------------------

fn norm_zip_path(p: &str) -> String {
    let s = p.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in s.trim_start_matches('/').split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/").to_ascii_lowercase()
}

struct McdxPackage {
    /// Lowercase normalized path -> raw entry bytes.
    entries: HashMap<String, Vec<u8>>,
    /// Basename (lowercase) -> raw entry bytes (fallback for rels).
    by_base: HashMap<String, Vec<u8>>,
    /// `Id` -> normalized target path (from `mathcad/_rels/worksheet.xml.rels`).
    rels: HashMap<String, String>,
    worksheet: XmlElem,
    calc_settings: Option<XmlElem>,
    pres_settings: Option<XmlElem>,
    flat_settings: Option<XmlElem>,
}

impl McdxPackage {
    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let cursor = Cursor::new(bytes);
        let mut zip =
            ZipArchive::new(cursor).map_err(|e| format!("invalid .mcdx ZIP archive: {e}"))?;

        let mut entries = HashMap::with_capacity(zip.len());
        let mut by_base = HashMap::with_capacity(zip.len());
        for i in 0..zip.len() {
            let mut file = zip
                .by_index(i)
                .map_err(|e| format!("failed to read ZIP entry #{i}: {e}"))?;
            if file.is_dir() {
                continue;
            }
            let norm = norm_zip_path(file.name());
            let mut buf = Vec::with_capacity(file.size().min(16 * 1024 * 1024) as usize);
            file.read_to_end(&mut buf)
                .map_err(|e| format!("failed to read ZIP entry {}: {e}", file.name()))?;
            if let Some(base) = norm.rsplit('/').next() {
                by_base.entry(base.to_string()).or_insert_with(|| buf.clone());
            }
            entries.insert(norm, buf);
        }

        let ws_bytes = Self::find_entry(&entries, "mathcad/worksheet.xml")
            .or_else(|| Self::find_entry_suffix(&entries, "/worksheet.xml"))
            .or_else(|| Self::find_entry(&entries, "worksheet.xml"))
            .ok_or_else(|| "missing mathcad/worksheet.xml in .mcdx package".to_string())?;
        let ws_str = decode_xml_bytes(ws_bytes)?;
        let worksheet = parse_xml(&ws_str)?;

        let calc_settings = Self::find_entry(&entries, "mathcad/settings/calculation.xml")
            .or_else(|| Self::find_entry_suffix(&entries, "/calculation.xml"))
            .and_then(|b| decode_xml_bytes(b).ok())
            .and_then(|s| parse_xml(&s).ok());

        let pres_settings = Self::find_entry(&entries, "mathcad/settings/presentation.xml")
            .or_else(|| Self::find_entry_suffix(&entries, "/presentation.xml"))
            .and_then(|b| decode_xml_bytes(b).ok())
            .and_then(|s| parse_xml(&s).ok());

        let flat_settings = Self::find_entry(&entries, "mathcad/settings.xml")
            .or_else(|| Self::find_entry_suffix(&entries, "/settings.xml"))
            .and_then(|b| decode_xml_bytes(b).ok())
            .and_then(|s| parse_xml(&s).ok());

        let mut rels = HashMap::new();
        if let Some(rels_bytes) = Self::find_entry(&entries, "mathcad/_rels/worksheet.xml.rels")
            .or_else(|| Self::find_entry_suffix(&entries, "/worksheet.xml.rels"))
        {
            if let Ok(rels_str) = decode_xml_bytes(rels_bytes) {
                if let Ok(rels_root) = parse_xml(&rels_str) {
                    for el in rels_root.elems() {
                        if el.name == "Relationship" {
                            if let (Some(id), Some(tgt)) = (el.attr("Id"), el.attr("Target")) {
                                let tgt_norm = norm_zip_path(tgt);
                                rels.insert(id.to_string(), tgt_norm);
                            }
                        }
                    }
                }
            }
        }

        Ok(Self {
            entries,
            by_base,
            rels,
            worksheet,
            calc_settings,
            pres_settings,
            flat_settings,
        })
    }

    fn find_entry<'a>(entries: &'a HashMap<String, Vec<u8>>, exact: &str) -> Option<&'a [u8]> {
        entries.get(exact).map(|v| v.as_slice())
    }

    fn find_entry_suffix<'a>(
        entries: &'a HashMap<String, Vec<u8>>,
        suffix: &str,
    ) -> Option<&'a [u8]> {
        entries
            .iter()
            .find(|(k, _)| k.ends_with(suffix))
            .map(|(_, v)| v.as_slice())
    }

    fn resolve_ref(&self, idref: &str) -> Option<(&str, &[u8])> {
        let tgt = self.rels.get(idref)?;
        if let Some(b) = self.entries.get(tgt.as_str()) {
            return Some((tgt.as_str(), b.as_slice()));
        }
        let with_prefix = format!("mathcad/{tgt}");
        if let Some(b) = self.entries.get(with_prefix.as_str()) {
            return Some((tgt.as_str(), b.as_slice()));
        }
        if let Some(base) = tgt.rsplit('/').next() {
            if let Some(b) = self.by_base.get(base) {
                return Some((tgt.as_str(), b.as_slice()));
            }
        }
        None
    }
}

fn decode_xml_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Ok(String::from_utf16_lossy(&units))
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        Ok(String::from_utf16_lossy(&units))
    } else {
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

// ---------------------------------------------------------------------------
// Settings extraction
// ---------------------------------------------------------------------------

struct SheetSettings {
    decimals: usize,
    origin: Option<String>,
    tol: Option<String>,
    base_font_size: f32,
}

fn extract_settings(pkg: &McdxPackage) -> SheetSettings {
    let mut decimals = 3usize;
    let mut origin = None;
    let mut tol = None;
    let mut base_font_size = 14.6667f32;

    let read_calc = |root: &XmlElem, origin: &mut Option<String>, tol: &mut Option<String>| {
        if let Some(biv) = root.find_descendant("builtInVariables") {
            if let Some(ao) = biv.attr("array-origin").map(str::trim) {
                if !ao.is_empty() && ao != "0" {
                    *origin = Some(ao.to_string());
                }
            }
            if let Some(ct) = biv.attr("convergence-tolerance").map(str::trim) {
                if !ct.is_empty() && ct != "0.001" {
                    *tol = Some(ct.to_string());
                }
            }
        }
    };

    let read_pres = |root: &XmlElem, decimals: &mut usize, base_font_size: &mut f32| {
        if let Some(general) = root.find_descendant("general") {
            if let Some(p) = general.attr("precision").and_then(|s| s.trim().parse::<usize>().ok()) {
                *decimals = p.min(15);
            }
        }
        if let Some(tr) = root.find_descendant("textRendering") {
            for ts in tr.elems().flat_map(|e| e.elems()) {
                if ts.name == "textStyle" && ts.attr("name") == Some("Normal") {
                    if let Some(fs) = ts.attr("font-size").and_then(|s| s.trim().parse::<f32>().ok())
                    {
                        if fs > 4.0 {
                            *base_font_size = fs;
                        }
                    }
                }
            }
        }
    };

    if let Some(cs) = &pkg.calc_settings {
        read_calc(cs, &mut origin, &mut tol);
    }
    if let Some(ps) = &pkg.pres_settings {
        read_pres(ps, &mut decimals, &mut base_font_size);
    }
    if let Some(fs) = &pkg.flat_settings {
        read_calc(fs, &mut origin, &mut tol);
        read_pres(fs, &mut decimals, &mut base_font_size);
    }

    SheetSettings { decimals, origin, tol, base_font_size }
}

// ---------------------------------------------------------------------------
// Region collection & import
// ---------------------------------------------------------------------------

struct RawRegion {
    left: f32,
    top: f32,
    kind: Kind,
    text: String,
    plot: Option<PlotSpec>,
    image: Option<ImageSpec>,
    width: Option<f32>,
    decimals: Option<usize>,
    disable_calc: Option<bool>,
}

struct ImportCtx<'a> {
    pkg: &'a McdxPackage,
    settings: &'a SheetSettings,
    raw: Vec<RawRegion>,
    tuple_counter: usize,
}

fn import_package(pkg: &McdxPackage) -> Result<Sheet, String> {
    let settings = extract_settings(pkg);

    let regions_container = pkg
        .worksheet
        .child("regions")
        .or_else(|| pkg.worksheet.find_descendant("regions"))
        .unwrap_or(&pkg.worksheet);

    let mut ctx = ImportCtx { pkg, settings: &settings, raw: Vec::new(), tuple_counter: 0 };
    ctx.walk_regions(regions_container, 0.0, 0.0);

    // Sort top-to-bottom, then left-to-right.
    ctx.raw.sort_by(|a, b| {
        a.top
            .partial_cmp(&b.top)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.left.partial_cmp(&b.left).unwrap_or(std::cmp::Ordering::Equal))
    });

    // Cluster regions with nearly identical `top` (within 2.0 Prime px) onto a single row `y`
    // while keeping every distinct row strictly monotonic.
    let mut sheet =
        Sheet { version: 1, decimals: settings.decimals, regions: Vec::with_capacity(ctx.raw.len() + 2), cache: None };
    let mut row_anchor_top: Option<f32> = None;
    let mut row_y = 0.0f32;
    let mut min_y = f32::INFINITY;
    let mut placed = Vec::with_capacity(ctx.raw.len());

    for r in ctx.raw {
        let same_row = row_anchor_top.map(|t| (r.top - t).abs() <= 2.0).unwrap_or(false);
        if !same_row {
            row_anchor_top = Some(r.top);
            let candidate = (r.top * SCALE).max(0.0).round();
            row_y = candidate.max(row_y);
        }
        let x = (r.left * SCALE).max(0.0).round();
        let y = row_y;
        min_y = min_y.min(y);
        placed.push((r, x, y));
    }

    let mut next_id = 1u64;
    let has_preamble = settings.origin.is_some() || settings.tol.is_some();
    let shift = if has_preamble && min_y < 24.0 { 24.0 } else { 0.0 };
    let mut preamble_x = 20.0f32;
    if let Some(ao) = &settings.origin {
        sheet.regions.push(Region {
            id: next_id,
            kind: Kind::Math,
            x: preamble_x,
            y: 4.0,
            text: format!("ORIGIN := {ao}"),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        next_id += 1;
        preamble_x += 120.0;
    }
    if let Some(tol) = &settings.tol {
        sheet.regions.push(Region {
            id: next_id,
            kind: Kind::Math,
            x: preamble_x,
            y: 4.0,
            text: format!("TOL := {tol}"),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        next_id += 1;
    }

    for (r, x, y) in placed {
        sheet.regions.push(Region {
            id: next_id,
            kind: r.kind,
            x,
            y: y + shift,
            text: r.text,
            plot: r.plot,
            image: r.image,
            width: r.width,
            decimals: r.decimals,
            disable_calc: r.disable_calc,
        });
        next_id += 1;
    }

    Ok(sheet)
}

fn parse_attr_f32(el: &XmlElem, key: &str) -> Option<f32> {
    el.attr(key).and_then(|s| s.trim().replace(',', ".").parse::<f32>().ok()).filter(|v| v.is_finite())
}

impl<'a> ImportCtx<'a> {
    fn walk_regions(&mut self, container: &XmlElem, off_x: f32, off_y: f32) {
        for el in container.elems() {
            if el.name == "region" {
                self.convert_region(el, off_x, off_y);
            }
        }
    }

    fn convert_region(&mut self, reg: &XmlElem, off_x: f32, off_y: f32) {
        let left = parse_attr_f32(reg, "left").unwrap_or(0.0) + off_x;
        let top = parse_attr_f32(reg, "top").unwrap_or(0.0) + off_y;
        let width_explicit = parse_attr_f32(reg, "width").filter(|&v| v > 0.0);
        let width = width_explicit
            .or_else(|| parse_attr_f32(reg, "actualWidth").filter(|&v| v > 0.0))
            .unwrap_or(300.0);
        let height = parse_attr_f32(reg, "height")
            .or_else(|| parse_attr_f32(reg, "actualHeight"))
            .filter(|&v| v > 0.0)
            .unwrap_or(190.0);

        let Some(main) = reg.elems().next() else { return };
        self.convert_region_content(reg, main, left, top, width_explicit, width, height);
    }

    #[allow(clippy::too_many_arguments)]
    fn convert_region_content(
        &mut self,
        reg: &XmlElem,
        main: &XmlElem,
        left: f32,
        top: f32,
        width_explicit: Option<f32>,
        width: f32,
        height: f32,
    ) {
        match main.name.as_str() {
            "math" => self.convert_math(main, left, top),
            "text" => self.convert_text(main, left, top, width_explicit, width),
            "plot" | "chart" => self.convert_plot(main, left, top, width, height),
            "picture" | "image" => self.convert_picture(main, left, top, width, height),
            "solveblock" => self.convert_solveblock(main, left, top),
            "Area" | "area" => {
                let inner = main.child("regions").unwrap_or(main);
                self.walk_regions(inner, left, top);
            }
            "spec-table" => {
                let mut y = top;
                for kid in main.elems() {
                    if kid.name == "math" {
                        self.convert_math(kid, left, y);
                        y += 22.0;
                    }
                }
            }
            "PiggybackNode" => {
                for kid in main.elems() {
                    self.convert_region_content(reg, kid, left, top, width_explicit, width, height);
                }
            }
            "pageBreak" | "mc14-conversion-loss-annotations" => {}
            _ => {
                if let Some(m) = main.child("math") {
                    self.convert_math(m, left, top);
                }
            }
        }
    }

    fn convert_math(&mut self, math_el: &XmlElem, left: f32, top: f32) {
        // Handle Prime UI controls (ComboBoxControl / TextBoxScriptableControl / ListBoxScriptableControl).
        if let Some(ctl) = find_control_element(math_el) {
            if let Some(regions) = self.control_to_regions(math_el, ctl, left, top) {
                self.raw.extend(regions);
                return;
            }
        }

        let reg_decimals = math_el
            .child("resultFormat")
            .and_then(|rf| {
                rf.elems().find(|e| {
                    matches!(
                        e.name.as_str(),
                        "general" | "decimal" | "scientific" | "engineering" | "fraction"
                    )
                })
            })
            .and_then(|num_fmt| num_fmt.attr("precision"))
            .and_then(|p| p.trim().parse::<usize>().ok())
            .map(|p| p.min(15));

        let disable_calc = math_el
            .attr("disable-calc")
            .map(|v| v.trim().eq_ignore_ascii_case("true"))
            .filter(|&b| b);

        let Some(first) = math_el.elems().find(|c| {
            !matches!(
                c.name.as_str(),
                "resultFormat" | "formattingOverride" | "provenance"
            )
        }) else {
            return;
        };

        let node = unwrap_provenance50(first);
        // Check for matrix destructuring assignment `[a; b; ...] := expr`
        if matches!(node.name.as_str(), "define" | "globalDefine") {
            let kids: Vec<&XmlElem> = node.elems().collect();
            if kids.len() >= 2 {
                let lhs = unwrap_provenance50(kids[0]);
                if lhs.name == "matrix" {
                    self.emit_tuple_define(lhs, kids[1], left, top, reg_decimals, disable_calc);
                    return;
                }
            }
        }

        let text = math50_stmt_to_text(node);
        if !text.is_empty() {
            self.raw.push(RawRegion {
                left,
                top,
                kind: Kind::Math,
                text,
                plot: None,
                image: None,
                width: None,
                decimals: reg_decimals,
                disable_calc,
            });
        }
    }

    fn emit_tuple_define(
        &mut self,
        lhs_mat: &XmlElem,
        rhs: &XmlElem,
        left: f32,
        top: f32,
        decimals: Option<usize>,
        disable_calc: Option<bool>,
    ) {
        let rows = lhs_mat.attr("rows").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        let cols = lhs_mat.attr("cols").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
        let elems: Vec<&XmlElem> = lhs_mat.elems().filter(|k| k.name != "display").collect();
        if elems.is_empty() {
            return;
        }
        self.tuple_counter += 1;
        let tmp = format!("_tuple_{}", self.tuple_counter);
        let rhs_norm = unwrap_provenance50(rhs);
        let rhs_text = if rhs_norm.name == "eval" {
            let (inner, unit) = extract_eval50(rhs_norm);
            if let Some(u) = unit {
                format!("{tmp} := {inner} = {u}")
            } else {
                format!("{tmp} := {inner} =")
            }
        } else {
            format!("{tmp} := {}", expr50_str(rhs_norm))
        };

        let mut y = top;
        self.raw.push(RawRegion {
            left,
            top: y,
            kind: Kind::Math,
            text: rhs_text,
            plot: None,
            image: None,
            width: None,
            decimals,
            disable_calc,
        });

        // Prime <ml:matrix> stores elements column-major: element (r, c) is at `c * rows + r`.
        if rows > 1 && cols > 1 && rows * cols == elems.len() {
            for r in 0..rows {
                for c in 0..cols {
                    let target = expr50_str(elems[c * rows + r]);
                    if target.is_empty() || target == "0" {
                        continue;
                    }
                    y += 4.0;
                    let r_idx = if r == 0 { "ORIGIN".to_string() } else { format!("ORIGIN + {r}") };
                    let c_idx = if c == 0 { "ORIGIN".to_string() } else { format!("ORIGIN + {c}") };
                    self.raw.push(RawRegion {
                        left,
                        top: y,
                        kind: Kind::Math,
                        text: format!("{target} := {tmp}[{r_idx}, {c_idx}]"),
                        plot: None,
                        image: None,
                        width: None,
                        decimals: None,
                        disable_calc,
                    });
                }
            }
        } else {
            for (idx, el) in elems.iter().enumerate() {
                let target = expr50_str(el);
                if target.is_empty() || target == "0" {
                    continue;
                }
                y += 4.0;
                let ix = if idx == 0 { "ORIGIN".to_string() } else { format!("ORIGIN + {idx}") };
                self.raw.push(RawRegion {
                    left,
                    top: y,
                    kind: Kind::Math,
                    text: format!("{target} := {tmp}[{ix}]"),
                    plot: None,
                    image: None,
                    width: None,
                    decimals: None,
                    disable_calc,
                });
            }
        }
    }

    fn control_to_regions(
        &self,
        math_el: &XmlElem,
        ctl: &XmlElem,
        left: f32,
        top: f32,
    ) -> Option<Vec<RawRegion>> {
        // 1. Control inside <ml:define>
        if let Some(def) = find_descendant_named(math_el, "define") {
            let kids: Vec<&XmlElem> = def.elems().collect();
            if kids.len() >= 2 {
                let lhs_text = match unwrap_provenance50(kids[0]).name.as_str() {
                    "function" => format_fn_header50(unwrap_provenance50(kids[0])),
                    other => {
                        let _ = other;
                        expr50_str(kids[0])
                    }
                };
                if let Some(val_text) = extract_control_value_expr(ctl) {
                    return Some(vec![RawRegion {
                        left,
                        top,
                        kind: Kind::Math,
                        text: format!("{lhs_text} := {val_text}"),
                        plot: None,
                        image: None,
                        width: None,
                        decimals: None,
                        disable_calc: None,
                    }]);
                }
            }
        }

        // 2. Standalone display control (e.g., TextBoxScriptableControl showing a status message)
        if let Some(vals) = ctl.child("vals").or_else(|| find_descendant_named(ctl, "vals")) {
            let texts: Vec<String> = vals
                .elems()
                .filter(|e| e.name == "val")
                .map(|e| e.text_content().trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !texts.is_empty() {
                let joined = texts.join("\n");
                return Some(vec![RawRegion {
                    left,
                    top,
                    kind: Kind::Text,
                    text: joined,
                    plot: None,
                    image: None,
                    width: None,
                    decimals: None,
                    disable_calc: None,
                }]);
            }
        }
        None
    }

    fn convert_solveblock(&mut self, sb: &XmlElem, base_x: f32, base_y: f32) {
        let Some(inner) = sb.child("regions").or_else(|| sb.find_descendant("regions")) else {
            return;
        };
        let mut children: Vec<&XmlElem> =
            inner.elems().filter(|e| e.name == "region").collect();

        // Sort children by category priority (guess-value -> constraint -> solver), then (top, left).
        fn cat_rank(r: &XmlElem) -> u8 {
            match r.attr("solve-block-category").unwrap_or("").to_ascii_lowercase().as_str() {
                "guess-value" | "guess" => 0,
                "constraint" => 1,
                "solver" => 2,
                _ => 1,
            }
        }
        children.sort_by(|a, b| {
            let ta = parse_attr_f32(a, "top").unwrap_or(0.0);
            let tb = parse_attr_f32(b, "top").unwrap_or(0.0);
            let la = parse_attr_f32(a, "left").unwrap_or(0.0);
            let lb = parse_attr_f32(b, "left").unwrap_or(0.0);
            cat_rank(a)
                .cmp(&cat_rank(b))
                .then_with(|| ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| la.partial_cmp(&lb).unwrap_or(std::cmp::Ordering::Equal))
        });

        let mut given_emitted = false;
        let mut last_guess_top = base_y;
        for child_reg in children {
            let cat = child_reg
                .attr("solve-block-category")
                .unwrap_or("")
                .to_ascii_lowercase();
            let ctop = parse_attr_f32(child_reg, "top").unwrap_or(0.0) + base_y;
            let cleft = parse_attr_f32(child_reg, "left").unwrap_or(0.0) + base_x;
            if cat == "guess-value" || cat == "guess" {
                last_guess_top = last_guess_top.max(ctop);
            }
            if matches!(cat.as_str(), "constraint" | "solver") && !given_emitted {
                // Place `Given` strictly after all guess-values and strictly before the first constraint.
                let given_top = if ctop > last_guess_top + 4.0 {
                    ctop - 4.0
                } else {
                    (last_guess_top + ctop) * 0.5
                };
                let given_top = if (given_top - last_guess_top).abs() < 2.5 {
                    last_guess_top + 3.0
                } else {
                    given_top
                };
                let adjusted_ctop = if ctop <= given_top + 2.5 { given_top + 3.0 } else { ctop };
                self.raw.push(RawRegion {
                    left: (cleft - 32.0).max(base_x).max(0.0),
                    top: given_top,
                    kind: Kind::Math,
                    text: "Given".to_string(),
                    plot: None,
                    image: None,
                    width: None,
                    decimals: None,
                    disable_calc: None,
                });
                given_emitted = true;
                self.convert_region_at(child_reg, cleft, adjusted_ctop);
                continue;
            }
            self.convert_region(child_reg, base_x, base_y);
        }
    }

    fn convert_region_at(&mut self, reg: &XmlElem, left: f32, top: f32) {
        let width_explicit = parse_attr_f32(reg, "width").filter(|&v| v > 0.0);
        let width = width_explicit
            .or_else(|| parse_attr_f32(reg, "actualWidth").filter(|&v| v > 0.0))
            .unwrap_or(300.0);
        let height = parse_attr_f32(reg, "height")
            .or_else(|| parse_attr_f32(reg, "actualHeight"))
            .filter(|&v| v > 0.0)
            .unwrap_or(190.0);
        let Some(main) = reg.elems().next() else { return };
        self.convert_region_content(reg, main, left, top, width_explicit, width, height);
    }

    fn convert_text(
        &mut self,
        text_el: &XmlElem,
        left: f32,
        top: f32,
        width_explicit: Option<f32>,
        _width: f32,
    ) {
        let mut xaml_root: Option<XmlElem> = None;

        if let Some(idref) = text_el.attr("item-idref") {
            if let Some((path, data)) = self.pkg.resolve_ref(idref) {
                xaml_root = parse_xaml_or_package(path, data);
            }
        }

        if xaml_root.is_none() {
            if let Some(inline) = text_el
                .elems()
                .find(|e| matches!(e.name.as_str(), "FlowDocument" | "Section"))
            {
                // Inline FlowDocument is often empty when `item-idref` holds the real content,
                // so only use it if it actually has children or text.
                if inline.elems().next().is_some() || !inline.text_content().trim().is_empty() {
                    xaml_root = Some(inline.clone());
                }
            }
        }

        let text = match xaml_root {
            Some(root) => xaml_to_markdown(&root, self.settings.base_font_size),
            None => text_el.text_content().trim().to_string(),
        };

        let locked = width_explicit.is_some()
            || text_el.attr("lock-width") == Some("true")
            || text_el.attr("use-page-width") == Some("true");

        self.raw.push(RawRegion {
            left,
            top,
            kind: Kind::Text,
            text,
            plot: None,
            image: None,
            width: if locked { width_explicit.map(|w| w * SCALE) } else { None },
            decimals: None,
            disable_calc: None,
        });
    }

    fn convert_plot(&mut self, plot_el: &XmlElem, left: f32, top: f32, width: f32, height: f32) {
        let inner = plot_el
            .elems()
            .find(|e| matches!(e.name.as_str(), "xyPlot" | "plot3D" | "contourPlot" | "polarPlot"))
            .unwrap_or(plot_el);

        let is_3d = inner.name == "plot3D" || inner.name == "contourPlot";

        let (gw, gh) = inner
            .child("graph-size")
            .map(|gs| {
                let w = parse_attr_f32(gs, "width").unwrap_or(width);
                let h = parse_attr_f32(gs, "height").unwrap_or(height);
                (w, h)
            })
            .unwrap_or((width, height));

        let mut x_exprs = Vec::new();
        let mut y_exprs = Vec::new();
        let mut z_exprs = Vec::new();
        let mut xmin = String::new();
        let mut xmax = String::new();
        let mut ymin = String::new();
        let mut ymax = String::new();

        let axes_container = inner.child("axes").unwrap_or(inner);
        for ax in axes_container.elems() {
            match ax.name.as_str() {
                "xAxis" => {
                    collect_axis_equations(ax, &mut x_exprs);
                    let (lo, hi) = extract_axis_bounds(ax);
                    if !lo.is_empty() {
                        xmin = lo;
                    }
                    if !hi.is_empty() {
                        xmax = hi;
                    }
                }
                "yAxis" => {
                    collect_axis_equations(ax, &mut y_exprs);
                    let (lo, hi) = extract_axis_bounds(ax);
                    if !lo.is_empty() {
                        ymin = lo;
                    }
                    if !hi.is_empty() {
                        ymax = hi;
                    }
                }
                "zAxis" => {
                    collect_axis_equations(ax, &mut z_exprs);
                }
                "plotEquations" | "plotEquation" | "traces" | "trace" | "contour" => {
                    collect_axis_equations(ax, &mut z_exprs);
                }
                _ => {}
            }
        }
        // Check direct children of `inner` (e.g. `plot3D` may place `traces` or `plotEquations` outside `<axes>`).
        if axes_container.name != inner.name {
            for k in inner.elems() {
                if matches!(k.name.as_str(), "plotEquations" | "plotEquation" | "contour") {
                    collect_axis_equations(k, &mut z_exprs);
                }
            }
        }

        let spec = if is_3d {
            let mut s = PlotSpec::default_3d();
            if let Some(x0) = x_exprs.into_iter().next() {
                s.x = x0;
            }
            if let Some(y0) = y_exprs.into_iter().next() {
                s.y = y0;
            }
            if !z_exprs.is_empty() {
                s.ys = z_exprs.join("; ");
            } else if !s.y.is_empty() && s.ys == PlotSpec::default_3d().ys {
                // Keep default if no z expression found.
            }
            if !xmin.is_empty() {
                s.xmin = xmin;
            }
            if !xmax.is_empty() {
                s.xmax = xmax;
            }
            if !ymin.is_empty() {
                s.ymin = ymin;
            }
            if !ymax.is_empty() {
                s.ymax = ymax;
            }
            s.w = (gw * SCALE).clamp(320.0, 640.0);
            s.h = (gh * SCALE).clamp(240.0, 460.0);
            s
        } else {
            let x = x_exprs.into_iter().next().unwrap_or_default();
            let ys = y_exprs.join("; ");
            PlotSpec {
                x,
                ys,
                xmin,
                xmax,
                w: (gw * SCALE).clamp(240.0, 640.0),
                h: (gh * SCALE).clamp(160.0, 420.0),
                ..PlotSpec::default()
            }
        };

        self.raw.push(RawRegion {
            left,
            top,
            kind: Kind::Plot,
            text: String::new(),
            plot: Some(spec),
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
    }

    fn convert_picture(
        &mut self,
        pic_el: &XmlElem,
        left: f32,
        top: f32,
        width: f32,
        height: f32,
    ) {
        let mut idref = pic_el.attr("item-idref").map(str::to_string);
        let mut dw = parse_attr_f32(pic_el, "display-width");
        let mut dh = parse_attr_f32(pic_el, "display-height");

        for kid in pic_el.elems() {
            if idref.is_none() {
                idref = kid.attr("item-idref").map(str::to_string);
            }
            if dw.is_none() {
                dw = parse_attr_f32(kid, "display-width");
            }
            if dh.is_none() {
                dh = parse_attr_f32(kid, "display-height");
            }
        }

        let disp_w = dw.filter(|&v| v > 0.0).unwrap_or(width);
        let disp_h = dh.filter(|&v| v > 0.0).unwrap_or(height);

        if let Some(ref_id) = idref {
            if let Some((_, data)) = self.pkg.resolve_ref(&ref_id) {
                if let Some(png_bytes) = image_bytes_to_png(data) {
                    let png_b64 = base64_encode(&png_bytes);
                    self.raw.push(RawRegion {
                        left,
                        top,
                        kind: Kind::Image,
                        text: String::new(),
                        plot: None,
                        image: Some(ImageSpec { png_b64, w: disp_w * SCALE, h: disp_h * SCALE }),
                        width: None,
                        decimals: None,
                        disable_calc: None,
                    });
                    return;
                }
            }
        }

        self.raw.push(RawRegion {
            left,
            top,
            kind: Kind::Text,
            text: "[Image]".to_string(),
            plot: None,
            image: None,
            width: Some(disp_w * SCALE),
            decimals: None,
            disable_calc: None,
        });
    }
}

// ---------------------------------------------------------------------------
// Plot helpers
// ---------------------------------------------------------------------------

fn collect_axis_equations(node: &XmlElem, out: &mut Vec<String>) {
    match node.name.as_str() {
        "plotEquation" => {
            if let Some(m) = node.elems().find(|e| e.name == "math") {
                if let Some(expr_el) = m
                    .elems()
                    .find(|e| !matches!(e.name.as_str(), "provenance" | "resultFormat"))
                {
                    let unwrapped = unwrap_provenance50(expr_el);
                    if unwrapped.name != "placeholder" {
                        let s = expr50_str(unwrapped);
                        if !s.is_empty() && s != "0" {
                            out.push(s);
                        }
                    }
                }
            }
        }
        _ => {
            for kid in node.elems() {
                if matches!(
                    kid.name.as_str(),
                    "plotEquations" | "plotEquation" | "traces" | "trace" | "contour"
                ) {
                    collect_axis_equations(kid, out);
                }
            }
        }
    }
}

fn extract_axis_bounds(ax: &XmlElem) -> (String, String) {
    let mut lo = String::new();
    let mut hi = String::new();
    if let Some(dom) = ax.child("xyDomain") {
        if let Some(sv) = dom.child("startValue").and_then(|e| e.elems().next()) {
            let sv = unwrap_provenance50(sv);
            if sv.name != "placeholder" {
                lo = expr50_str(sv);
            }
        }
        if let Some(ev) = dom.child("endValue").and_then(|e| e.elems().next()) {
            let ev = unwrap_provenance50(ev);
            if ev.name != "placeholder" {
                hi = expr50_str(ev);
            }
        }
    }
    if lo.is_empty() {
        if let Some(s) = ax.attr("start").map(str::trim).filter(|s| !s.is_empty()) {
            lo = s.to_string();
        }
    }
    if hi.is_empty() {
        if let Some(s) = ax.attr("end").map(str::trim).filter(|s| !s.is_empty()) {
            hi = s.to_string();
        }
    }
    (lo, hi)
}

// ---------------------------------------------------------------------------
// Image decoding / PNG conversion
// ---------------------------------------------------------------------------

fn image_bytes_to_png(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(data.to_vec());
    }
    if let Ok(img) = image::load_from_memory(data) {
        let mut out = Cursor::new(Vec::new());
        if img.write_to(&mut out, image::ImageFormat::Png).is_ok() {
            return Some(out.into_inner());
        }
    }
    if data.starts_with(b"BM") {
        return bmp_to_png(data);
    }
    None
}

fn bmp_to_png(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 54 || &data[0..2] != b"BM" {
        return None;
    }
    let off = u32::from_le_bytes(data[10..14].try_into().ok()?) as usize;
    let hdr_size = u32::from_le_bytes(data[14..18].try_into().ok()?) as usize;
    if hdr_size < 40 || data.len() < 14 + hdr_size {
        return None;
    }
    let w_raw = i32::from_le_bytes(data[18..22].try_into().ok()?);
    let h_raw = i32::from_le_bytes(data[22..26].try_into().ok()?);
    let bpp = u16::from_le_bytes(data[28..30].try_into().ok()?) as usize;
    let comp = u32::from_le_bytes(data[30..34].try_into().ok()?);
    if w_raw <= 0 || h_raw == 0 || !matches!(bpp, 24 | 32 | 8) || !matches!(comp, 0 | 3) {
        return None;
    }
    let w = w_raw as usize;
    let top_down = h_raw < 0;
    let h = h_raw.unsigned_abs() as usize;
    let mut pstart = 14 + hdr_size;
    let mut palette = Vec::new();
    if bpp <= 8 {
        let ncol = u32::from_le_bytes(data[46..50].try_into().ok()?) as usize;
        let ncol = if ncol == 0 { 1usize << bpp } else { ncol };
        for i in 0..ncol {
            let idx = pstart + i * 4;
            if idx + 3 > data.len() {
                return None;
            }
            palette.push([data[idx + 2], data[idx + 1], data[idx]]);
        }
        pstart += ncol * 4;
    }
    let base = if off > 0 { off } else { pstart };
    let row_bytes = ((w * bpp + 31) / 32) * 4;
    if base + h.saturating_mul(row_bytes) > data.len() {
        return None;
    }

    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let ry = if top_down { y } else { h - 1 - y };
        let row = &data[base + ry * row_bytes..base + (ry + 1) * row_bytes];
        match bpp {
            24 => {
                for x in 0..w {
                    rgba.extend_from_slice(&[row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255]);
                }
            }
            32 => {
                for x in 0..w {
                    rgba.extend_from_slice(&[
                        row[x * 4 + 2],
                        row[x * 4 + 1],
                        row[x * 4],
                        row[x * 4 + 3],
                    ]);
                }
            }
            8 => {
                for x in 0..w {
                    let c = palette.get(row[x] as usize).copied().unwrap_or([row[x]; 3]);
                    rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
            _ => return None,
        }
    }

    let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

// ---------------------------------------------------------------------------
// XAML text package -> Markdown
// ---------------------------------------------------------------------------

fn parse_xaml_or_package(path: &str, data: &[u8]) -> Option<XmlElem> {
    if path.ends_with(".xamlpackage") || data.starts_with(b"PK") {
        let mut zip = ZipArchive::new(Cursor::new(data)).ok()?;
        let mut target_idx = None;
        for i in 0..zip.len() {
            if let Ok(f) = zip.by_index(i) {
                let low = f.name().to_ascii_lowercase();
                if low.ends_with("document.xaml") {
                    target_idx = Some(i);
                    break;
                }
                if target_idx.is_none() && low.ends_with(".xaml") {
                    target_idx = Some(i);
                }
            }
        }
        let idx = target_idx?;
        let mut f = zip.by_index(idx).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        let xml = decode_xml_bytes(&buf).ok()?;
        parse_xml(&xml).ok()
    } else {
        let xml = decode_xml_bytes(data).ok()?;
        parse_xml(&xml).ok()
    }
}

#[derive(Clone, Default)]
struct XamlStyle {
    bold: bool,
    italic: bool,
    font_size: Option<f32>,
    style_name: Option<String>,
}

fn update_xaml_style(el: &XmlElem, parent: &XamlStyle) -> XamlStyle {
    let mut st = parent.clone();
    if let Some(fw) = el.attr("FontWeight") {
        if matches!(
            fw.trim().to_ascii_lowercase().as_str(),
            "bold" | "extrabold" | "semibold" | "black"
        ) {
            st.bold = true;
        }
    }
    if let Some(fs) = el.attr("FontStyle") {
        if matches!(fs.trim().to_ascii_lowercase().as_str(), "italic" | "oblique") {
            st.italic = true;
        }
    }
    if let Some(fz) = el.attr("FontSize").and_then(|s| s.trim().parse::<f32>().ok()) {
        st.font_size = Some(fz);
    }
    if let Some(sn) = el.attr("style") {
        st.style_name = Some(sn.to_string());
    }
    match el.name.as_str() {
        "Bold" => st.bold = true,
        "Italic" => st.italic = true,
        _ => {}
    }
    st
}

fn xaml_to_markdown(root: &XmlElem, base_font_size: f32) -> String {
    let base = update_xaml_style(root, &XamlStyle::default());
    let mut lines: Vec<String> = Vec::new();
    let mut has_para = false;
    collect_xaml_blocks(root, &base, base_font_size, false, &mut lines, &mut has_para);
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    if has_para {
        lines.join("\n")
    } else {
        root.text_content().trim().to_string()
    }
}

fn collect_xaml_blocks(
    node: &XmlElem,
    style: &XamlStyle,
    base_font_size: f32,
    in_list: bool,
    lines: &mut Vec<String>,
    has_para: &mut bool,
) {
    for kid in node.elems() {
        match kid.name.as_str() {
            "Paragraph" => {
                *has_para = true;
                let st = update_xaml_style(kid, style);
                let mut text = String::new();
                let mut max_fs = st.font_size.unwrap_or(base_font_size);
                let mut run_style_name = st.style_name.clone();
                collect_xaml_inlines(kid, &st, &mut text, &mut max_fs, &mut run_style_name);

                let trimmed = text.trim_end_matches(&['\r', '\n'][..]);
                let formatted = if !trimmed.trim().is_empty() {
                    let body = trimmed.trim_start_matches(&['\n', '\t'][..]);
                    let sname = run_style_name.as_deref().unwrap_or("").to_ascii_lowercase();
                    if in_list && !body.starts_with("- ") {
                        format!("- {body}")
                    } else if !body.starts_with('#') {
                        let clean_heading = |b: &str| -> String {
                            let b = b.trim();
                            if let Some(inner) = b.strip_prefix("**").and_then(|s| s.strip_suffix("**")) {
                                if !inner.contains("**") {
                                    return inner.to_string();
                                }
                            }
                            b.to_string()
                        };
                        if sname == "title" || sname == "heading 1" || max_fs >= (base_font_size * 1.45).max(20.0) {
                            format!("# {}", clean_heading(body))
                        } else if sname == "subtitle" || sname == "heading 2" || max_fs >= (base_font_size * 1.2).max(16.5) {
                            format!("## {}", clean_heading(body))
                        } else if sname == "heading 3" {
                            format!("### {}", clean_heading(body))
                        } else {
                            body.to_string()
                        }
                    } else {
                        body.to_string()
                    }
                } else {
                    String::new()
                };
                if !formatted.is_empty() || !lines.is_empty() {
                    lines.push(formatted);
                }
            }
            "List" | "ListItem" => {
                let st = update_xaml_style(kid, style);
                collect_xaml_blocks(kid, &st, base_font_size, true, lines, has_para);
            }
            _ => {
                let st = update_xaml_style(kid, style);
                collect_xaml_blocks(kid, &st, base_font_size, in_list, lines, has_para);
            }
        }
    }
}

fn collect_xaml_inlines(
    node: &XmlElem,
    style: &XamlStyle,
    out: &mut String,
    max_fs: &mut f32,
    first_style_name: &mut Option<String>,
) {
    let mut i = 0;
    while i < node.children.len() {
        match &node.children[i] {
            XmlChild::Text(t) => {
                out.push_str(t);
            }
            XmlChild::Elem(sub) => match sub.name.as_str() {
                "LineBreak" => out.push('\n'),
                "Subscript" | "LiteralSubscript" | "Superscript" => {
                    out.push_str(&sub.text_content());
                }
                "InlineUIContainer" => {
                    let t = sub.text_content();
                    if t.trim().is_empty() {
                        out.push_str("[object]");
                    } else {
                        out.push_str(t.trim());
                    }
                }
                _ => {
                    let st = update_xaml_style(sub, style);
                    if let Some(fs) = st.font_size {
                        if fs > *max_fs {
                            *max_fs = fs;
                        }
                    }
                    if first_style_name.is_none() && st.style_name.is_some() {
                        *first_style_name = st.style_name.clone();
                    }
                    let add_bold = !style.bold && st.bold;
                    let add_italic = !style.italic && st.italic;
                    if add_bold || add_italic {
                        let mut inner = String::new();
                        collect_xaml_inlines(sub, &st, &mut inner, max_fs, first_style_name);
                        let marker = match (add_bold, add_italic) {
                            (true, true) => "***",
                            (true, false) => "**",
                            (false, true) => "*",
                            (false, false) => "",
                        };
                        push_wrapped_inline(out, &inner, marker);
                    } else {
                        collect_xaml_inlines(sub, &st, out, max_fs, first_style_name);
                    }
                }
            },
        }
        i += 1;
    }
}

fn push_wrapped_inline(out: &mut String, inner: &str, marker: &str) {
    for (idx, seg) in inner.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed_start = seg.trim_start_matches(|c: char| c == ' ' || c == '\t');
        let leading = &seg[..seg.len() - trimmed_start.len()];
        let core = trimmed_start.trim_end_matches(|c: char| c == ' ' || c == '\t');
        let trailing = &trimmed_start[core.len()..];
        if core.is_empty() {
            out.push_str(seg);
        } else {
            out.push_str(leading);
            out.push_str(marker);
            out.push_str(core);
            out.push_str(marker);
            out.push_str(trailing);
        }
    }
}

// ---------------------------------------------------------------------------
// Control helpers (ComboBoxControl / TextBoxScriptableControl)
// ---------------------------------------------------------------------------

fn is_control_tag(name: &str) -> bool {
    name.ends_with("Control")
        || matches!(
            name,
            "ComboBoxControl"
                | "ListBoxScriptableControl"
                | "TextBoxScriptableControl"
                | "CheckBoxControl"
                | "RadioButtonControl"
                | "ButtonControl"
                | "inputControlInputField"
        )
}

fn find_control_element(el: &XmlElem) -> Option<&XmlElem> {
    if is_control_tag(&el.name) {
        return Some(el);
    }
    for kid in el.elems() {
        if let Some(found) = find_control_element(kid) {
            return Some(found);
        }
    }
    None
}

fn find_descendant_named<'a>(el: &'a XmlElem, name: &str) -> Option<&'a XmlElem> {
    if el.name == name {
        return Some(el);
    }
    for kid in el.elems() {
        if let Some(found) = find_descendant_named(kid, name) {
            return Some(found);
        }
    }
    None
}

fn extract_control_value_expr(ctl: &XmlElem) -> Option<String> {
    match ctl.name.as_str() {
        "ComboBoxControl" => {
            let cols = ctl.attr("cols").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1).max(1);
            let sel = ctl
                .attr("SelectedRow")
                .or_else(|| ctl.attr("SelectedIndex"))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let values: Vec<&XmlElem> = ctl
                .child("ComboBoxValues")
                .map(|v| v.elems().collect())
                .unwrap_or_default();
            let factors: Vec<&XmlElem> = ctl
                .child("ComboBoxScaleFactors")
                .map(|f| f.elems().collect())
                .unwrap_or_default();
            if values.is_empty() {
                return None;
            }
            let mut row_vals = Vec::new();
            for c in 0..cols {
                let pos = sel * cols + c;
                let Some(&vel) = values.get(pos) else { continue };
                let s = expr50_str(vel);
                if let Some(&fact) = factors.get(c) {
                    if fact.name == "real" {
                        let ft = fact.text_content();
                        let ft = ft.trim();
                        if let Ok(fv) = ft.parse::<f64>() {
                            if (fv - 1.0).abs() > 1e-12 {
                                row_vals.push(format!("{s} * {ft}"));
                                continue;
                            }
                        }
                    }
                }
                row_vals.push(s);
            }
            if row_vals.is_empty() {
                None
            } else if row_vals.len() == 1 {
                Some(row_vals.into_iter().next().unwrap())
            } else {
                Some(format!("[{}]", row_vals.join("; ")))
            }
        }
        "TextBoxScriptableControl" | "ListBoxScriptableControl" => {
            let vals = find_descendant_named(ctl, "vals")?;
            let val = vals.elems().find(|e| e.name == "val")?;
            let txt = val.text_content();
            let txt = txt.trim();
            if txt.is_empty() {
                return None;
            }
            if txt.parse::<f64>().is_ok() {
                Some(txt.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// math50 -> math30 normalization + expression/statement formatting
// ---------------------------------------------------------------------------

fn unwrap_provenance50(mut el: &XmlElem) -> &XmlElem {
    while el.name == "provenance" {
        let next = el.elems().rev().find(|c| {
            !matches!(
                c.name.as_str(),
                "originRef" | "parentRef" | "comment" | "originComment" | "contentHash"
            )
        });
        match next {
            Some(inner) => el = inner,
            None => break,
        }
    }
    el
}

fn elem_empty(name: &str) -> XmlElem {
    XmlElem { name: name.to_string(), attrs: Vec::new(), children: Vec::new() }
}

fn elem_with_children(name: &str, children: Vec<XmlElem>) -> XmlElem {
    XmlElem {
        name: name.to_string(),
        attrs: Vec::new(),
        children: children.into_iter().map(XmlChild::Elem).collect(),
    }
}

fn elem_text(name: &str, text: String) -> XmlElem {
    XmlElem { name: name.to_string(), attrs: Vec::new(), children: vec![XmlChild::Text(text)] }
}

fn extract_id_parts(el: &XmlElem) -> (String, String) {
    let mut base = String::new();
    let mut subs: Vec<String> = Vec::new();

    fn walk(node: &XmlElem, in_sub: bool, base: &mut String, subs: &mut Vec<String>) {
        for ch in &node.children {
            match ch {
                XmlChild::Text(t) => {
                    if in_sub {
                        subs.push(t.clone());
                    } else {
                        base.push_str(t);
                    }
                }
                XmlChild::Elem(sub) => match sub.name.as_str() {
                    "Subscript" | "LiteralSubscript" => {
                        let mut part = String::new();
                        collect_plain_text(sub, &mut part);
                        let trimmed = part.trim();
                        if !trimmed.is_empty() {
                            subs.push(trimmed.to_string());
                        }
                    }
                    _ => walk(sub, in_sub, base, subs),
                },
            }
        }
    }

    fn collect_plain_text(el: &XmlElem, out: &mut String) {
        for ch in &el.children {
            match ch {
                XmlChild::Text(t) => out.push_str(t),
                XmlChild::Elem(e) => collect_plain_text(e, out),
            }
        }
    }

    walk(el, false, &mut base, &mut subs);
    let sub_attr = el.attr("subscript").map(str::trim).filter(|s| !s.is_empty());
    let sub_joined = if subs.is_empty() {
        sub_attr.unwrap_or("").to_string()
    } else {
        subs.join("_")
    };
    (base, sub_joined)
}

fn make_origin_index(offset: usize) -> XmlElem {
    if offset == 0 {
        elem_text("id", "ORIGIN".to_string())
    } else {
        elem_with_children(
            "apply",
            vec![
                elem_empty("plus"),
                elem_text("id", "ORIGIN".to_string()),
                elem_text("real", offset.to_string()),
            ],
        )
    }
}

fn make_submatrix_col(mat: XmlElem, col: XmlElem) -> XmlElem {
    let rows_call = elem_with_children("apply", vec![elem_text("id", "rows".into()), mat.clone()]);
    let end_row = elem_with_children(
        "apply",
        vec![
            elem_empty("minus"),
            elem_with_children(
                "apply",
                vec![elem_empty("plus"), elem_text("id", "ORIGIN".into()), rows_call],
            ),
            elem_text("real", "1".into()),
        ],
    );
    let seq = elem_with_children(
        "sequence",
        vec![mat, make_origin_index(0), end_row, col.clone(), col],
    );
    elem_with_children("apply", vec![elem_text("id", "submatrix".into()), seq])
}

fn make_submatrix_row(mat: XmlElem, row: XmlElem) -> XmlElem {
    let cols_call = elem_with_children("apply", vec![elem_text("id", "cols".into()), mat.clone()]);
    let end_col = elem_with_children(
        "apply",
        vec![
            elem_empty("minus"),
            elem_with_children(
                "apply",
                vec![elem_empty("plus"), elem_text("id", "ORIGIN".into()), cols_call],
            ),
            elem_text("real", "1".into()),
        ],
    );
    let seq = elem_with_children(
        "sequence",
        vec![mat, row.clone(), row, make_origin_index(0), end_col],
    );
    elem_with_children("apply", vec![elem_text("id", "submatrix".into()), seq])
}

fn normalize_math50_list(el: &XmlElem, in_prog: bool) -> Vec<XmlElem> {
    let el = unwrap_provenance50(el);
    match el.name.as_str() {
        "provenance" | "display" | "algorithm" | "formattingOverride" => Vec::new(),
        "id" => {
            let (mut base, sub) = extract_id_parts(el);
            let is_kw = el
                .attr("labels")
                .map(|l| l.eq_ignore_ascii_case("KEYWORD"))
                .unwrap_or(false);
            if is_kw {
                base = match base.trim().to_ascii_lowercase().as_str() {
                    "find" => "Find".to_string(),
                    "minerr" => "Minerr".to_string(),
                    "odesolve" => "odesolve".to_string(),
                    _ => base,
                };
            }
            if base.is_empty() && sub.is_empty() {
                return vec![elem_empty("placeholder")];
            }
            let mut attrs = Vec::new();
            if !sub.is_empty() {
                attrs.push(("subscript".to_string(), sub));
            }
            vec![XmlElem {
                name: "id".to_string(),
                attrs,
                children: vec![XmlChild::Text(base)],
            }]
        }
        "apply" => vec![normalize_apply50(el)],
        "if" => {
            let stmts = normalize_if50(el);
            if in_prog {
                stmts
            } else {
                vec![elem_with_children("program", stmts)]
            }
        }
        "localDefine" => normalize_local_define50(el, in_prog),
        "program" => {
            let mut stmts = Vec::new();
            for kid in el.elems() {
                stmts.extend(normalize_math50_list(kid, true));
            }
            if stmts.is_empty() {
                stmts.push(elem_empty("placeholder"));
            }
            vec![elem_with_children("program", stmts)]
        }
        "for" => vec![normalize_for50(el)],
        "while" => vec![normalize_while50(el)],
        "tryCatch" => vec![normalize_try_catch50(el)],
        "matrix" => {
            let mut attrs = Vec::new();
            if let Some(r) = el.attr("rows") {
                attrs.push(("rows".into(), r.to_string()));
            }
            if let Some(c) = el.attr("cols") {
                attrs.push(("cols".into(), c.to_string()));
            }
            let children = el
                .elems()
                .filter(|k| k.name != "display")
                .map(|k| normalize_math50_single(k, false))
                .map(XmlChild::Elem)
                .collect();
            vec![XmlElem { name: "matrix".into(), attrs, children }]
        }
        _ => {
            let mut children = Vec::with_capacity(el.children.len());
            for ch in &el.children {
                match ch {
                    XmlChild::Text(t) => children.push(XmlChild::Text(t.clone())),
                    XmlChild::Elem(sub) => {
                        for norm in normalize_math50_list(sub, false) {
                            children.push(XmlChild::Elem(norm));
                        }
                    }
                }
            }
            vec![XmlElem {
                name: el.name.clone(),
                attrs: el.attrs.clone(),
                children,
            }]
        }
    }
}

fn normalize_math50_single(el: &XmlElem, in_prog: bool) -> XmlElem {
    let mut items = normalize_math50_list(el, in_prog);
    match items.len() {
        0 => elem_empty("placeholder"),
        1 => items.pop().unwrap(),
        _ => elem_with_children("program", items),
    }
}

fn normalize_apply50(el: &XmlElem) -> XmlElem {
    let kids: Vec<&XmlElem> = el.elems().collect();
    if kids.is_empty() {
        return elem_empty("placeholder");
    }
    let head = unwrap_provenance50(kids[0]);
    let rest = &kids[1..];
    match head.name.as_str() {
        "nthRoot" => {
            if rest.len() == 1 {
                return elem_with_children(
                    "apply",
                    vec![elem_empty("sqrt"), normalize_math50_single(rest[0], false)],
                );
            }
            if rest.len() >= 2 && unwrap_provenance50(rest[0]).name == "placeholder" {
                return elem_with_children(
                    "apply",
                    vec![elem_empty("sqrt"), normalize_math50_single(rest[1], false)],
                );
            }
            let mut out = vec![elem_empty("nthRoot")];
            for r in rest {
                out.push(normalize_math50_single(r, false));
            }
            elem_with_children("apply", out)
        }
        "scale" => {
            if rest.len() == 2 {
                let r0 = unwrap_provenance50(rest[0]);
                let r1 = unwrap_provenance50(rest[1]);
                if r0.name == "placeholder" {
                    return normalize_math50_single(r1, false);
                }
                if r1.name == "placeholder" {
                    return normalize_math50_single(r0, false);
                }
                return elem_with_children(
                    "apply",
                    vec![
                        elem_empty("mult"),
                        normalize_math50_single(r0, false),
                        normalize_math50_single(r1, false),
                    ],
                );
            }
            let mut out = vec![elem_empty("mult")];
            for r in rest {
                out.push(normalize_math50_single(r, false));
            }
            elem_with_children("apply", out)
        }
        "matcol" => {
            if rest.len() >= 2 {
                let m = normalize_math50_single(rest[0], false);
                let col = normalize_math50_single(rest[1], false);
                return make_submatrix_col(m, col);
            }
            elem_empty("placeholder")
        }
        "matrow" => {
            if rest.len() >= 2 {
                let m = normalize_math50_single(rest[0], false);
                let row = normalize_math50_single(rest[1], false);
                return make_submatrix_row(m, row);
            }
            elem_empty("placeholder")
        }
        "xor" => {
            if rest.len() >= 2 {
                let a = normalize_math50_single(rest[0], false);
                let b = normalize_math50_single(rest[1], false);
                let a_nz = elem_with_children(
                    "apply",
                    vec![elem_empty("notEqual"), a, elem_text("real", "0".into())],
                );
                let b_nz = elem_with_children(
                    "apply",
                    vec![elem_empty("notEqual"), b, elem_text("real", "0".into())],
                );
                return elem_with_children("apply", vec![elem_empty("notEqual"), a_nz, b_nz]);
            }
            elem_empty("placeholder")
        }
        _ => {
            let mut out = vec![normalize_math50_single(head, false)];
            for r in rest {
                out.push(normalize_math50_single(r, false));
            }
            elem_with_children("apply", out)
        }
    }
}

fn normalize_local_define50(el: &XmlElem, in_prog: bool) -> Vec<XmlElem> {
    let kids: Vec<&XmlElem> = el.elems().collect();
    if kids.len() < 2 {
        return vec![elem_empty("placeholder")];
    }
    let lhs = unwrap_provenance50(kids[0]);
    let rhs = normalize_math50_single(kids[1], false);
    if lhs.name == "apply" {
        let lkids: Vec<&XmlElem> = lhs.elems().collect();
        if lkids.len() >= 3 && unwrap_provenance50(lkids[0]).name == "matcol" {
            let mat = normalize_math50_single(lkids[1], false);
            let col = normalize_math50_single(lkids[2], false);
            let tmp_id = elem_text("id", "_col_tmp".into());
            let assign_tmp = elem_with_children("localDefine", vec![tmp_id.clone(), rhs]);
            let r_var = elem_text("id", "_r".into());
            let rows_tmp = elem_with_children(
                "apply",
                vec![elem_text("id", "rows".into()), tmp_id.clone()],
            );
            let end_r = elem_with_children(
                "apply",
                vec![
                    elem_empty("minus"),
                    elem_with_children(
                        "apply",
                        vec![elem_empty("plus"), elem_text("id", "ORIGIN".into()), rows_tmp],
                    ),
                    elem_text("real", "1".into()),
                ],
            );
            let range = elem_with_children("range", vec![make_origin_index(0), end_r]);
            let target = elem_with_children(
                "apply",
                vec![elem_empty("indexer"), mat, r_var.clone(), col],
            );
            let source = elem_with_children(
                "apply",
                vec![elem_empty("indexer"), tmp_id, r_var.clone()],
            );
            let body = elem_with_children("localDefine", vec![target, source]);
            let loop_el = elem_with_children("for", vec![r_var, range, body]);
            if in_prog {
                return vec![assign_tmp, loop_el];
            }
            return vec![elem_with_children("program", vec![assign_tmp, loop_el])];
        }
    }
    vec![elem_with_children("localDefine", vec![normalize_math50_single(lhs, false), rhs])]
}

fn normalize_if50(el: &XmlElem) -> Vec<XmlElem> {
    let mut segments: Vec<(XmlElem, Vec<XmlElem>)> = Vec::new();
    let mut else_stmts: Option<Vec<XmlElem>> = None;

    let collect_body = |body: &XmlElem| -> Vec<XmlElem> {
        let mut out = Vec::new();
        for kid in body.elems() {
            let kid = unwrap_provenance50(kid);
            if kid.name == "program" {
                for s in kid.elems() {
                    out.extend(normalize_math50_list(s, true));
                }
            } else {
                out.extend(normalize_math50_list(kid, true));
            }
        }
        out
    };

    let kids: Vec<&XmlElem> = el.elems().collect();
    let mut i = 0usize;
    while i < kids.len() {
        let k = unwrap_provenance50(kids[i]);
        match k.name.as_str() {
            "test" => {
                let cond = k
                    .elems()
                    .next()
                    .map(|c| normalize_math50_single(c, false))
                    .unwrap_or_else(|| elem_empty("placeholder"));
                let mut then_stmts = Vec::new();
                if i + 1 < kids.len() && unwrap_provenance50(kids[i + 1]).name == "then" {
                    then_stmts = collect_body(unwrap_provenance50(kids[i + 1]));
                    i += 1;
                }
                segments.push((cond, then_stmts));
            }
            "elseif" | "alsoif" => {
                let mut cond = elem_empty("placeholder");
                let mut then_stmts = Vec::new();
                for sub in k.elems() {
                    let sub = unwrap_provenance50(sub);
                    if sub.name == "test" {
                        if let Some(c) = sub.elems().next() {
                            cond = normalize_math50_single(c, false);
                        }
                    } else if sub.name == "then" {
                        then_stmts = collect_body(sub);
                    }
                }
                segments.push((cond, then_stmts));
            }
            "then" => {
                let body = collect_body(k);
                if let Some(last) = segments.last_mut() {
                    last.1 = body;
                } else {
                    segments.push((elem_empty("placeholder"), body));
                }
            }
            "else" | "otherwise" => {
                else_stmts = Some(collect_body(k));
            }
            _ => {}
        }
        i += 1;
    }

    if segments.is_empty() {
        return Vec::new();
    }

    let wrap = |mut stmts: Vec<XmlElem>| -> XmlElem {
        match stmts.len() {
            0 => elem_empty("placeholder"),
            1 => stmts.pop().unwrap(),
            _ => elem_with_children("program", stmts),
        }
    };

    let mut tail: Option<XmlElem> = else_stmts.map(|s| elem_with_children("otherwise", vec![wrap(s)]));
    for (cond, stmts) in segments[1..].iter().cloned().rev() {
        let node = elem_with_children("ifThen", vec![cond, wrap(stmts)]);
        let oth_body = if let Some(t) = tail {
            elem_with_children("program", vec![node, t])
        } else {
            node
        };
        tail = Some(elem_with_children("otherwise", vec![oth_body]));
    }

    let (c0, s0) = segments.into_iter().next().unwrap();
    let head = elem_with_children("ifThen", vec![c0, wrap(s0)]);
    let mut out = vec![head];
    if let Some(t) = tail {
        out.push(t);
    }
    out
}

fn normalize_for50(el: &XmlElem) -> XmlElem {
    let kids: Vec<&XmlElem> = el.elems().collect();
    if kids.len() >= 3 {
        let var = normalize_math50_single(kids[0], false);
        let iter = normalize_math50_single(kids[1], false);
        let mut body_stmts = Vec::new();
        for b in &kids[2..] {
            body_stmts.extend(normalize_math50_list(b, true));
        }
        let body = match body_stmts.len() {
            0 => elem_empty("placeholder"),
            1 => body_stmts.pop().unwrap(),
            _ => elem_with_children("program", body_stmts),
        };
        elem_with_children("for", vec![var, iter, body])
    } else {
        let norm: Vec<XmlElem> = kids.iter().map(|k| normalize_math50_single(k, false)).collect();
        elem_with_children("for", norm)
    }
}

fn normalize_while50(el: &XmlElem) -> XmlElem {
    let kids: Vec<&XmlElem> = el.elems().collect();
    if kids.is_empty() {
        return elem_with_children("while", vec![elem_empty("placeholder"), elem_empty("placeholder")]);
    }
    let first = unwrap_provenance50(kids[0]);
    let cond = if first.name == "test" {
        first
            .elems()
            .next()
            .map(|c| normalize_math50_single(c, false))
            .unwrap_or_else(|| elem_empty("placeholder"))
    } else {
        normalize_math50_single(first, false)
    };
    let mut body_stmts = Vec::new();
    for b in &kids[1..] {
        body_stmts.extend(normalize_math50_list(b, true));
    }
    let body = match body_stmts.len() {
        0 => elem_empty("placeholder"),
        1 => body_stmts.pop().unwrap(),
        _ => elem_with_children("program", body_stmts),
    };
    elem_with_children("while", vec![cond, body])
}

fn normalize_try_catch50(el: &XmlElem) -> XmlElem {
    let mut branches: Vec<XmlElem> = el
        .elems()
        .map(|k| normalize_math50_single(k, true))
        .collect();
    while branches.len() < 2 {
        branches.push(elem_empty("placeholder"));
    }
    elem_with_children("tryCatch", branches)
}

fn expr50_str(el: &XmlElem) -> String {
    let norm = normalize_math50_single(el, false);
    emit_expr(&norm).0
}

fn format_fn_header50(fn_el: &XmlElem) -> String {
    let mut kids = fn_el.elems();
    let name = kids.next().map(expr50_str).unwrap_or_else(|| "f".into());
    let mut params = Vec::new();
    for k in kids {
        let k = unwrap_provenance50(k);
        if k.name == "boundVars" {
            for v in k.elems() {
                params.push(expr50_str(v));
            }
        } else {
            params.push(expr50_str(k));
        }
    }
    format!("{name}({})", params.join(", "))
}

fn extract_eval50(eval_el: &XmlElem) -> (String, Option<String>) {
    let mut expr_node = None;
    let mut unit = None;
    for k in eval_el.elems() {
        match k.name.as_str() {
            "result" => {}
            "unitOverride" => {
                if let Some(u_node) = k.elems().next() {
                    let u_node = unwrap_provenance50(u_node);
                    if u_node.name != "placeholder" {
                        let ut = expr50_str(u_node);
                        if !ut.is_empty() && ut != "0" {
                            unit = Some(ut);
                        }
                    }
                }
            }
            _ if expr_node.is_none() => expr_node = Some(k),
            _ => {}
        }
    }
    let inner = expr_node.map(expr50_str).unwrap_or_else(|| "0".into());
    (inner, unit)
}

fn math50_stmt_to_text(node: &XmlElem) -> String {
    let node = unwrap_provenance50(node);
    match node.name.as_str() {
        "define" | "globalDefine" => {
            let kids: Vec<&XmlElem> = node.elems().collect();
            if kids.len() < 2 {
                return kids.first().map(|k| expr50_str(k)).unwrap_or_default();
            }
            let lhs = unwrap_provenance50(kids[0]);
            let rhs = unwrap_provenance50(kids[1]);
            let lhs_text = match lhs.name.as_str() {
                "function" => format_fn_header50(lhs),
                _ => expr50_str(lhs),
            };
            if rhs.name == "eval" {
                let (inner, unit) = extract_eval50(rhs);
                if let Some(u) = unit {
                    format!("{lhs_text} := {inner} = {u}")
                } else {
                    format!("{lhs_text} := {inner} =")
                }
            } else {
                format!("{lhs_text} := {}", expr50_str(rhs))
            }
        }
        "eval" => {
            if let Some(inner) = node.elems().map(unwrap_provenance50).find(|e| e.name == "symEval") {
                return crate::xmcd::symbolic_stmt_to_text(inner, expr50_str);
            }
            let (inner, unit) = extract_eval50(node);
            if let Some(u) = unit {
                format!("{inner} = {u}")
            } else {
                format!("{inner} =")
            }
        }
        "symEval" => crate::xmcd::symbolic_stmt_to_text(node, expr50_str),
        _ => expr50_str(node),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math;
    use crate::model::calculate;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn load_example(name: &str) -> Sheet {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("reference")
            .join("mcdx2xmcd")
            .join("examples")
            .join(name);
        import_mcdx_file(&path).unwrap_or_else(|e| panic!("failed to import {name}: {e}"))
    }

    fn diag_sheet(label: &str, sheet: &Sheet) {
        let calc = calculate(sheet);
        let mut n_text = 0usize;
        let mut n_math = 0usize;
        let mut n_plot = 0usize;
        let mut n_image = 0usize;
        let mut n_math_ok = 0usize;
        let mut parse_errs = Vec::new();
        let mut string_parse_errs = 0usize;
        let mut eval_errs = Vec::new();

        for id in sheet.order() {
            let r = sheet.get(id).unwrap();
            match r.kind {
                Kind::Text => n_text += 1,
                Kind::Math => {
                    n_math += 1;
                    if let Err(pe) = math::parse_stmt(&r.text) {
                        if r.text.contains('"') && pe.contains("unexpected character '\"'") {
                            string_parse_errs += 1;
                        } else {
                            parse_errs.push((id, r.text.clone(), pe));
                        }
                    } else if let Some(rr) = calc.results.get(&id) {
                        if let Some(ee) = &rr.error {
                            eval_errs.push((id, r.text.clone(), ee.clone()));
                        } else {
                            n_math_ok += 1;
                        }
                    }
                }
                Kind::Plot => {
                    n_plot += 1;
                    if let Some(rr) = calc.results.get(&id) {
                        if let Some(pd) = &rr.plot {
                            if let Some(pe) = &pd.error {
                                eval_errs.push((id, format!("[plot x={} ys={}]", r.plot.as_ref().map(|p| p.x.as_str()).unwrap_or(""), r.plot.as_ref().map(|p| p.ys.as_str()).unwrap_or("")), pe.clone()));
                            }
                        }
                    }
                }
                Kind::Image => n_image += 1,
            }
        }
        eprintln!(
            "[{label}] regions={} (text={n_text}, math={n_math}, plot={n_plot}, image={n_image}), decimals={}, math_eval_ok={n_math_ok}/{n_math}, str_lit_skipped={string_parse_errs}, parse_errs={}, eval_errs={}, calc_ms={:.2}",
            sheet.regions.len(),
            sheet.decimals,
            parse_errs.len(),
            eval_errs.len(),
            calc.millis
        );
        for (id, txt, err) in &parse_errs {
            eprintln!("  PARSE ERR R{id}: {err} | {txt}");
        }
        for (id, txt, err) in eval_errs.iter().take(20) {
            eprintln!("  EVAL  ERR R{id}: {err} | {txt}");
        }
        if eval_errs.len() > 20 {
            eprintln!("  ... and {} more eval errors", eval_errs.len() - 20);
        }
        assert!(
            parse_errs.is_empty(),
            "[{label}] expected zero non-string math parse errors, got: {parse_errs:?}"
        );
    }

    #[test]
    fn import_real_seed_mcdx() {
        let sheet = load_example("seed.mcdx");
        assert!(!sheet.regions.is_empty());
        assert_eq!(sheet.decimals, 3);
        diag_sheet("seed.mcdx", &sheet);

        let texts: Vec<&str> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Text)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(texts.len(), 3);
        assert!(texts[0].contains("Seed and rnorm"));

        let maths: Vec<&str> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Math)
            .map(|r| r.text.as_str())
            .collect();
        assert!(maths.iter().any(|m| m.starts_with("p := 1000")));
        assert!(maths.iter().any(|m| m.starts_with("Same(p, μ, σ) := prog(")));
        assert!(maths.iter().any(|m| m.contains("range[n] := n")));

        let plots: Vec<&PlotSpec> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Plot)
            .filter_map(|r| r.plot.as_ref())
            .collect();
        assert_eq!(plots.len(), 1);
        assert_eq!(plots[0].x, "range");
        assert_eq!(plots[0].ys, "same");
    }

    #[test]
    fn import_real_rc_col_mcdx() {
        let sheet = load_example("RC_col.mcdx");
        assert!(sheet.regions.len() > 200);
        assert_eq!(sheet.decimals, 2);
        diag_sheet("RC_col.mcdx", &sheet);

        let texts: Vec<&str> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Text)
            .map(|r| r.text.as_str())
            .collect();
        assert!(!texts.is_empty());
        assert!(texts.iter().any(|t| t.contains("**Forces**")));
        assert!(texts.iter().any(|t| t.contains("Effects can be neglected!")));

        let maths: Vec<&str> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Math)
            .map(|r| r.text.as_str())
            .collect();
        // TOL from calculation.xml (0.0001)
        assert!(maths.iter().any(|m| *m == "TOL := 0.0001"));
        // Subscripted variable + units
        assert!(maths.iter().any(|m| m.starts_with("E_s := 200 * GPa")));
        // Column-major matrix check for Contour: [-1, -1; -1, 1; 1, 1; 1, -1; -1, -1]
        assert!(
            maths
                .iter()
                .any(|m| m.contains("Contour := ") && m.contains("[-1, -1; -1, 1; 1, 1; 1, -1; -1, -1]")),
            "expected column-major Contour matrix"
        );
        // Solveblock expansion: Given ... Find(...)
        assert!(maths.iter().any(|m| *m == "Given"));
        assert!(maths.iter().any(|m| m.contains("solve_strain(N, Mx, My) := Find(e, kx, ky)")));
        // sqrt from nthRoot + placeholder
        assert!(maths.iter().any(|m| m.contains("sqrt(")));
        assert!(!maths.iter().any(|m| m.contains("nthroot(0,")));

        let plots: Vec<&PlotSpec> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Plot)
            .filter_map(|r| r.plot.as_ref())
            .collect();
        assert_eq!(plots.len(), 3);
        assert!(plots[0].ys.contains("submatrix(Contour"));
    }

    #[test]
    fn import_synthetic_features_area_image_solve_3d_text() {
        let mut xpkg_buf = Vec::new();
        {
            let mut zx = zip::ZipWriter::new(Cursor::new(&mut xpkg_buf));
            zx.start_file("Xaml/Document.xaml", SimpleFileOptions::default()).unwrap();
            zx.write_all(
                br#"<Section xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" FontSize="14.6667">
<Paragraph><Run FontSize="24" FontWeight="Bold">Main Title</Run></Paragraph>
<Paragraph><Run>Normal </Run><Bold>bold</Bold><Run> and </Run><Italic>italic</Italic></Paragraph>
</Section>"#,
            )
            .unwrap();
            zx.finish().unwrap();
        }

        // 1x1 PNG
        let png = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let ws = r#"<?xml version="1.0" encoding="utf-8"?>
<worksheet xmlns="http://schemas.mathsoft.com/worksheet50" xmlns:ml="http://schemas.mathsoft.com/math50">
<regions>
  <region region-id="1" width="300" top="10" left="20">
    <text item-idref="Rtxt"/>
  </region>
  <region region-id="2" top="80" left="20">
    <Area><regions>
      <region region-id="20" top="10" left="10">
        <math><ml:globalDefine><ml:id>k</ml:id><ml:real>5</ml:real></ml:globalDefine></math>
      </region>
    </regions></Area>
  </region>
  <region region-id="3" top="120" left="20" width="200" height="150">
    <picture><png item-idref="Rimg" display-width="100" display-height="80"/></picture>
  </region>
  <region region-id="4" top="300" left="20" width="350" height="250">
    <plot><plot3D><axes>
      <xAxis start="-2" end="2"><plotEquations><plotEquation><math><ml:id>x</ml:id></math></plotEquation></plotEquations></xAxis>
      <yAxis start="-2" end="2"><plotEquations><plotEquation><math><ml:id>y</ml:id></math></plotEquation></plotEquations></yAxis>
      <zAxis><plotEquations><plotEquation><math><ml:apply><ml:plus/><ml:id>x</ml:id><ml:id>y</ml:id></ml:apply></math></plotEquation></plotEquations></zAxis>
    </axes></plot3D></plot>
  </region>
  <region region-id="5" top="600" left="20">
    <solveblock><regions>
      <region region-id="50" top="10" left="10" solve-block-category="guess-value">
        <math><ml:define><ml:id>a</ml:id><ml:real>1</ml:real></ml:define></math>
      </region>
      <region region-id="51" top="40" left="10" solve-block-category="constraint">
        <math><ml:apply><ml:equal/><ml:apply><ml:pow/><ml:id>a</ml:id><ml:real>2</ml:real></ml:apply><ml:real>9</ml:real></ml:apply></math>
      </region>
      <region region-id="52" top="70" left="10" solve-block-category="solver">
        <math><ml:eval><ml:apply><ml:id labels="KEYWORD">find</ml:id><ml:id>a</ml:id></ml:apply></ml:eval></math>
      </region>
    </regions></solveblock>
  </region>
</regions>
</worksheet>"#;

        let rels = r#"<?xml version="1.0" encoding="utf-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Type="t" Target="/mathcad/xaml/Doc.XamlPackage" Id="Rtxt"/>
  <Relationship Type="i" Target="media/pic.png" Id="Rimg"/>
</Relationships>"#;

        let settings = r#"<?xml version="1.0" encoding="utf-8"?>
<settings><builtInVariables array-origin="1"/><general precision="4"/></settings>"#;

        let mut mcdx_buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut mcdx_buf));
            z.start_file(r"mathcad\worksheet.xml", SimpleFileOptions::default()).unwrap();
            z.write_all(ws.as_bytes()).unwrap();
            z.start_file("Mathcad/settings.xml", SimpleFileOptions::default()).unwrap();
            z.write_all(settings.as_bytes()).unwrap();
            z.start_file("mathcad/_rels/worksheet.xml.rels", SimpleFileOptions::default()).unwrap();
            z.write_all(rels.as_bytes()).unwrap();
            z.start_file("mathcad/xaml/Doc.XamlPackage", SimpleFileOptions::default()).unwrap();
            z.write_all(&xpkg_buf).unwrap();
            z.start_file("mathcad/media/pic.png", SimpleFileOptions::default()).unwrap();
            z.write_all(&png).unwrap();
            z.finish().unwrap();
        }

        let sheet = import_mcdx_bytes(&mcdx_buf).expect("synthetic mcdx import");
        assert_eq!(sheet.decimals, 4);
        assert!(sheet.regions.iter().any(|r| r.text == "ORIGIN := 1"));
        assert!(sheet.regions.iter().any(|r| r.kind == Kind::Text && r.text == "# Main Title\nNormal **bold** and *italic*" && r.width.is_some()));
        assert!(sheet.regions.iter().any(|r| r.kind == Kind::Math && r.text == "k := 5"));
        assert!(sheet.regions.iter().any(|r| r.kind == Kind::Image && r.image.is_some()));
        assert!(sheet.regions.iter().any(|r| r.kind == Kind::Plot && r.plot.as_ref().is_some_and(|p| p.is_3d && p.ys == "x + y")));
        let calc = calculate(&sheet);
        let find_id = sheet
            .regions
            .iter()
            .find(|r| r.text.contains("Find(a)"))
            .unwrap()
            .id;
        let solved = calc.results.get(&find_id).unwrap().shown.as_ref().unwrap().value.scalar().unwrap();
        assert!((solved - 3.0).abs() < 1e-4, "expected 3.0, got {solved}");
    }

    #[test]
    fn import_bmp_image_and_math50_constructs_and_errors() {
        assert!(import_mcdx_bytes(b"not a zip").is_err());

        let mut empty_zip = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut empty_zip));
            z.start_file("dummy.txt", SimpleFileOptions::default()).unwrap();
            z.write_all(b"hello").unwrap();
            z.finish().unwrap();
        }
        assert!(import_mcdx_bytes(&empty_zip).is_err());

        // Minimal 2x1 24bpp BMP (row padded to 4 bytes: 2*3 = 6 -> padded to 8 bytes)
        let mut bmp = vec![0u8; 54 + 8];
        let bmp_len = bmp.len() as u32;
        bmp[0..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&bmp_len.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&1i32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        bmp[54..60].copy_from_slice(&[0, 0, 255, 0, 255, 0]);

        let ws = r#"<?xml version="1.0" encoding="utf-8"?>
<worksheet xmlns="http://schemas.mathsoft.com/worksheet50" xmlns:ml="http://schemas.mathsoft.com/math50">
<regions>
  <region region-id="1" top="10" left="20">
    <picture><bmp item-idref="Rbmp" display-width="50" display-height="25"/></picture>
  </region>
  <region region-id="2" top="50" left="20">
    <math><ml:define><ml:id>cb</ml:id>
      <ml:ComboBoxControl rows="2" cols="1" SelectedRow="1">
        <ml:ComboBoxScaleFactors><ml:real>10</ml:real></ml:ComboBoxScaleFactors>
        <ml:ComboBoxValues><ml:real>2</ml:real><ml:real>3</ml:real></ml:ComboBoxValues>
      </ml:ComboBoxControl>
    </ml:define></math>
  </region>
  <region region-id="3" top="90" left="20">
    <math><ml:define><ml:function><ml:id>pw</ml:id><ml:boundVars><ml:id>x</ml:id></ml:boundVars></ml:function>
      <ml:if>
        <ml:test><ml:apply><ml:lessThan/><ml:id>x</ml:id><ml:real>0</ml:real></ml:apply></ml:test>
        <ml:then><ml:program><ml:real>-1</ml:real></ml:program></ml:then>
        <ml:elseif><ml:test><ml:apply><ml:equal/><ml:id>x</ml:id><ml:real>0</ml:real></ml:apply></ml:test>
          <ml:then><ml:program><ml:real>0</ml:real></ml:program></ml:then></ml:elseif>
        <ml:else><ml:program><ml:real>1</ml:real></ml:program></ml:else>
      </ml:if>
    </ml:define></math>
  </region>
  <region region-id="4" top="130" left="20">
    <math><ml:eval><ml:apply><ml:plus/>
      <ml:apply><ml:id>pw</ml:id><ml:real>5</ml:real></ml:apply>
      <ml:apply><ml:plus/>
        <ml:apply><ml:nthRoot/><ml:real>3</ml:real><ml:real>8</ml:real></ml:apply>
        <ml:id>cb</ml:id>
      </ml:apply>
    </ml:apply></ml:eval></math>
  </region>
  <region region-id="5" top="170" left="20">
    <math><ml:eval><ml:apply><ml:scale/><ml:real>100</ml:real><ml:id>cm</ml:id></ml:apply><ml:unitOverride><ml:id>m</ml:id></ml:unitOverride></ml:eval></math>
  </region>
</regions>
</worksheet>"#;

        let rels = r#"<?xml version="1.0" encoding="utf-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Type="i" Target="/mathcad/media/img.bmp" Id="Rbmp"/>
</Relationships>"#;

        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut buf));
            z.start_file("mathcad/worksheet.xml", SimpleFileOptions::default()).unwrap();
            z.write_all(ws.as_bytes()).unwrap();
            z.start_file("mathcad/_rels/worksheet.xml.rels", SimpleFileOptions::default()).unwrap();
            z.write_all(rels.as_bytes()).unwrap();
            z.start_file("mathcad/media/img.bmp", SimpleFileOptions::default()).unwrap();
            z.write_all(&bmp).unwrap();
            z.finish().unwrap();
        }

        let sheet = import_mcdx_bytes(&buf).expect("bmp+math50 import");
        let img = sheet.regions.iter().find(|r| r.kind == Kind::Image).unwrap().image.as_ref().unwrap();
        let decoded = crate::xmcd::base64_decode(&img.png_b64).unwrap();
        assert!(decoded.starts_with(b"\x89PNG\r\n\x1a\n"));

        let calc = calculate(&sheet);
        let r4 = sheet.regions.iter().find(|r| r.text.contains("pw(5)")).unwrap().id;
        let v4 = calc.results.get(&r4).unwrap().shown.as_ref().unwrap().value.scalar().unwrap();
        assert!((v4 - 33.0).abs() < 1e-9, "1 + 2 + 30 = 33, got {v4}");

        let r5 = sheet.regions.iter().find(|r| r.text.contains("100 * cm = m")).unwrap().id;
        let v5 = calc.results.get(&r5).unwrap().shown.as_ref().unwrap().value.scalar().unwrap();
        assert!((v5 - 1.0).abs() < 1e-9);
    }
}
