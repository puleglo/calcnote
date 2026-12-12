//! MCP (Model Context Protocol) stdio JSON-RPC 2.0 server for CalcNote.
//!
//! Allows AI agents to list, read, create, edit, calculate, import, and export
//! CalcNote worksheets directly using the native CalcNote math engine.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use calcnote::{math, model, vault, xmcd};
use model::{Kind, PlotSpec, Region, Sheet};
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut vault_dir = vault::default_vault();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--vault" && i + 1 < args.len() {
            vault_dir = PathBuf::from(&args[i + 1]);
            i += 1;
        } else if args[i] == "--help" || args[i] == "-h" {
            eprintln!("calcnote-mcp [--vault <folder>]");
            return;
        }
        i += 1;
    }

    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                let _ = writeln!(stdout, "{err}");
                let _ = stdout.flush();
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Value::Null);

        // Notifications have no `id` and expect no response.
        if id.is_none() {
            continue;
        }
        let id = id.unwrap();

        let resp = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "calcnote-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tool_schemas() }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let tool_args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match dispatch_tool(&vault_dir, name, &tool_args) {
                    Ok(val) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string())
                            }],
                            "isError": false
                        }
                    }),
                    Err(msg) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": msg }],
                            "isError": true
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
}

fn tool_schemas() -> Value {
    json!([
        {
            "name": "list_worksheets",
            "description": "List all worksheets (.calc, .xmcd, .mcdx, .sm) in the CalcNote vault.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "vault": { "type": "string", "description": "Optional custom vault directory path." }
                }
            }
        },
        {
            "name": "read_worksheet",
            "description": "Read a worksheet and calculate all regions, returning regions (id, kind, x, y, text, calculated value, errors) and summary variables.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path inside the vault (e.g. '2 ступени.calc' or 'Physics/Projectile motion') or absolute path." },
                    "include_images": { "type": "boolean", "description": "Include base64 PNG payloads of Image regions (default false)." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "create_worksheet",
            "description": "Create a new CalcNote worksheet (.calc) in the vault, optionally populated with initial regions, and return its calculated state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path inside the vault (e.g. 'MyCalc.calc') or absolute path." },
                    "decimals": { "type": "integer", "description": "Default decimal places (default 4)." },
                    "overwrite": { "type": "boolean", "description": "Overwrite if file already exists (default false)." },
                    "regions": {
                        "type": "array",
                        "description": "Optional initial regions to add in order.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "kind": { "type": "string", "enum": ["Math", "Text", "Plot"] },
                                "text": { "type": "string" },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "decimals": { "type": "integer" },
                                "plot": { "type": "object" }
                            },
                            "required": ["kind"]
                        }
                    }
                },
                "required": ["path"]
            }
        },
        {
            "name": "add_region",
            "description": "Add a Math, Text, or Plot (2D/3D) region to a worksheet, save it, and return the new region's id and calculated result.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Worksheet path (relative to vault or absolute)." },
                    "kind": { "type": "string", "enum": ["Math", "Text", "Plot"], "description": "Region type (default Math)." },
                    "text": { "type": "string", "description": "Formula or markdown text content." },
                    "x": { "type": "number", "description": "X coordinate in pixels (default 40)." },
                    "y": { "type": "number", "description": "Y coordinate in pixels (default: placed below the lowest existing region)." },
                    "decimals": { "type": "integer", "description": "Optional per-region decimal precision." },
                    "plot": {
                        "type": "object",
                        "description": "Plot settings when kind == 'Plot': { x, ys, xmin, xmax, is_3d, y, ymin, ymax, w, h }."
                    }
                },
                "required": ["path"]
            }
        },
        {
            "name": "update_region",
            "description": "Update an existing region's text, position, precision, or plot settings by region id, save the worksheet, and return recalculated result.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Worksheet path." },
                    "id": { "type": "integer", "description": "Region ID to update." },
                    "text": { "type": "string", "description": "New text/formula." },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "decimals": { "type": ["integer", "null"] },
                    "disable_calc": { "type": ["boolean", "null"] },
                    "plot": { "type": "object" }
                },
                "required": ["path", "id"]
            }
        },
        {
            "name": "delete_region",
            "description": "Delete a region by id from a worksheet and save it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Worksheet path." },
                    "id": { "type": "integer", "description": "Region ID to remove." }
                },
                "required": ["path", "id"]
            }
        },
        {
            "name": "calculate_worksheet",
            "description": "Recalculate a worksheet and return a compact summary of all variables, evaluated results, and any errors.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Worksheet path." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "eval_expression",
            "description": "Evaluate one or more CalcNote math statements in a fresh sandbox (supports units, matrices, int, sum, rkfixed, Given/Find, prog) without modifying any file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "statements": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ordered list of math statements, e.g. ['x := 5 m', 't := 2 s', 'v := x / t =']."
                    },
                    "decimals": { "type": "integer", "description": "Decimal places for display (default 6)." }
                },
                "required": ["statements"]
            }
        },
        {
            "name": "import_file",
            "description": "Import a Mathcad 15 (.xmcd), Mathcad Prime (.mcdx), or SMath Studio (.sm) file into the CalcNote vault as a .calc worksheet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source_path": { "type": "string", "description": "Absolute path to the .xmcd, .mcdx, or .sm file." },
                    "dest_path": { "type": "string", "description": "Optional destination path in the vault (defaults to <stem>.calc)." }
                },
                "required": ["source_path"]
            }
        },
        {
            "name": "export_xmcd",
            "description": "Export a CalcNote worksheet to a Mathcad 15 (.xmcd) file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Source worksheet path (relative to vault or absolute)." },
                    "dest_path": { "type": "string", "description": "Destination .xmcd file path." },
                    "split_range_eval": { "type": "boolean", "description": "Split `a[i] := expr =` into `a[i] := expr` + separate `a[i] =` table for Mathcad 15 (default true)." }
                },
                "required": ["path", "dest_path"]
            }
        },
        {
            "name": "render_plot",
            "description": "Render a worksheet plot as PNG using definitions above the plot.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "region_id": { "type": "integer", "minimum": 1 },
                    "width": { "type": "integer", "minimum": 160, "maximum": 4096, "default": 640 },
                    "height": { "type": "integer", "minimum": 120, "maximum": 4096, "default": 420 },
                    "theme": { "type": "string", "enum": ["light", "dark"], "default": "light" },
                    "output_path": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "export_docx",
            "description": "Export a worksheet as a Word report with optional GOST 7.32 layout.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "output_path": { "type": "string" },
                    "gost_style": { "type": "boolean", "default": true },
                    "include_plots": { "type": "boolean", "default": true },
                    "title": { "type": "string" }
                },
                "required": ["path", "output_path"]
            }
        },
        {
            "name": "export_pdf",
            "description": "Export a worksheet as a paginated A4 PDF report.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "output_path": { "type": "string" },
                    "include_plots": { "type": "boolean", "default": true },
                    "title": { "type": "string" }
                },
                "required": ["path", "output_path"]
            }
        }
    ])
}

fn resolve_sheet_path(vault_dir: &Path, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        return p;
    }
    let joined = vault_dir.join(&p);
    if joined.exists() {
        return joined;
    }
    if joined.extension().is_none() {
        let with_ext = joined.with_extension(vault::EXT);
        if with_ext.exists() {
            return with_ext;
        }
        return with_ext;
    }
    joined
}

fn parse_kind(s: Option<&str>) -> Result<Kind, String> {
    match s.unwrap_or("Math") {
        "Math" | "math" => Ok(Kind::Math),
        "Text" | "text" => Ok(Kind::Text),
        "Plot" | "plot" => Ok(Kind::Plot),
        other => Err(format!("Unsupported region kind '{other}' (expected Math, Text, or Plot)")),
    }
}

fn apply_plot_patch(spec: &mut PlotSpec, patch: &Value) {
    if let Some(v) = patch.get("x").and_then(Value::as_str) { spec.x = v.to_string(); }
    if let Some(v) = patch.get("ys").and_then(Value::as_str) { spec.ys = v.to_string(); }
    if let Some(v) = patch.get("xmin").and_then(Value::as_str) { spec.xmin = v.to_string(); }
    if let Some(v) = patch.get("xmax").and_then(Value::as_str) { spec.xmax = v.to_string(); }
    if let Some(v) = patch.get("is_3d").and_then(Value::as_bool) { spec.is_3d = v; }
    if let Some(v) = patch.get("y").and_then(Value::as_str) { spec.y = v.to_string(); }
    if let Some(v) = patch.get("ymin").and_then(Value::as_str) { spec.ymin = v.to_string(); }
    if let Some(v) = patch.get("ymax").and_then(Value::as_str) { spec.ymax = v.to_string(); }
    if let Some(v) = patch.get("w").and_then(Value::as_f64) { spec.w = v as f32; }
    if let Some(v) = patch.get("h").and_then(Value::as_f64) { spec.h = v as f32; }
}

fn shown_to_text(s: &math::Shown, decimals: usize) -> String {
    let val_str = model::value_text(&s.value, decimals);
    if s.unit.is_empty() {
        val_str
    } else {
        let u: String = s
            .unit
            .iter()
            .map(|(n, p)| if (*p - 1.0).abs() < 1e-9 { n.clone() } else { format!("{n}^{p}") })
            .collect::<Vec<_>>()
            .join("·");
        format!("{val_str} {u}")
    }
}

fn region_output(region: &model::RegionResult, decimals: usize) -> Option<String> {
    region.sym_shown.as_ref().map(calcnote::symbolic::format_expr)
        .or_else(|| region.shown.as_ref().map(|s| shown_to_text(s, decimals)))
}

fn calc_summary_json(sheet: &Sheet, path: Option<&Path>, include_regions: bool, include_images: bool) -> Value {
    let calc = model::calculate_in_dir(sheet, path.and_then(Path::parent).map(Path::to_path_buf));
    let mut errors = Vec::new();
    let mut regions_out = Vec::new();

    for id in sheet.order() {
        let Some(r) = sheet.get(id) else { continue };
        let res = calc.results.get(&id);
        let dec = r.decimals.unwrap_or(sheet.decimals);
        let value_str = res.and_then(|x| region_output(x, dec));
        let err_str = res.and_then(|x| x.error.clone());
        if let Some(ref e) = err_str {
            errors.push(json!({ "id": r.id, "text": r.text, "error": e }));
        }
        if include_regions {
            let mut obj = json!({
                "id": r.id,
                "kind": format!("{:?}", r.kind),
                "x": r.x,
                "y": r.y,
                "text": r.text,
            });
            if let Some(v) = value_str {
                obj["result"] = json!(v);
            }
            if let Some(e) = err_str {
                obj["error"] = json!(e);
            }
            if let Some(d) = r.decimals {
                obj["decimals"] = json!(d);
            }
            if let Some(dc) = r.disable_calc {
                obj["disable_calc"] = json!(dc);
            }
            if let Some(ref p) = r.plot {
                obj["plot"] = json!({
                    "is_3d": p.is_3d,
                    "x": p.x,
                    "ys": p.ys,
                    "xmin": p.xmin,
                    "xmax": p.xmax,
                    "y": p.y,
                    "ymin": p.ymin,
                    "ymax": p.ymax,
                    "w": p.w,
                    "h": p.h,
                });
            }
            if let Some(ref img) = r.image {
                if include_images {
                    obj["image"] = json!({ "w": img.w, "h": img.h, "png_b64": img.png_b64 });
                } else {
                    obj["image"] = json!({ "w": img.w, "h": img.h });
                }
            }
            regions_out.push(obj);
        }
    }

    let vars: Vec<Value> = calc
        .vars
        .iter()
        .map(|(k, v)| json!({ "name": k, "value": v }))
        .collect();

    let mut out = json!({
        "decimals": sheet.decimals,
        "region_count": sheet.regions.len(),
        "calc_ms": (calc.millis * 100.0).round() / 100.0,
        "error_count": errors.len(),
        "errors": errors,
        "vars": vars,
    });
    if include_regions {
        out["regions"] = Value::Array(regions_out);
    }
    if !calc.trace_log.is_empty() {
        out["trace"] = json!(calc.trace_log.iter().map(|(label, value)| json!({
            "label": label, "value": value
        })).collect::<Vec<_>>());
    }
    out
}

fn get_output_path(vault_dir: &Path, raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() { return Err("output_path must not be empty".into()); }
    Ok(vault_dir.join(raw))
}

fn render_plot_tool(vault_dir: &Path, args: &Value) -> Result<Value, String> {
    let path = resolve_sheet_path(vault_dir, args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?);
    let dimension = |name, default| match args.get(name) {
        Some(value) => value.as_u64().and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| format!("{name} must be a positive integer")),
        None => Ok(default),
    };
    let (width, height) = (dimension("width", 640)?, dimension("height", 420)?);
    let light = match args.get("theme") {
        None => true,
        Some(value) => match value.as_str() {
            Some("light") => true, Some("dark") => false,
            _ => return Err("theme must be light or dark".into()),
        }
    };
    let sheet = vault::load(&path)?;
    let region = if let Some(id) = args.get("region_id") {
        let id = id.as_u64().ok_or("region_id must be an integer")?;
        sheet.get(id).filter(|r| r.kind == Kind::Plot).ok_or("region_id is not a plot region")?
    } else {
        sheet.order().into_iter().filter_map(|id| sheet.get(id))
            .find(|r| r.kind == Kind::Plot).ok_or("worksheet has no plot regions")?
    };
    let spec = region.plot.clone().unwrap_or_default();
    let calc = model::calculate_to(&sheet, path.parent().map(Path::to_path_buf), Some(region.id));
    let data = calc.results.get(&region.id).and_then(|r| r.plot.as_ref()).ok_or("plot data unavailable")?;
    let png = calcnote::plot_render::render_data_png(&spec, data, width, height, light)?;
    let mut result = json!({"region_id": region.id, "width": width, "height": height,
        "png_base64": xmcd::base64_encode(&png)});
    if let Some(output) = args.get("output_path") {
        let dest = get_output_path(vault_dir, output.as_str().ok_or("output_path must be a string")?)?;
        if dest == path || (dest.exists() && dest.canonicalize().ok() == path.canonicalize().ok()) {
            return Err("output_path must be different from the source worksheet".into());
        }
        vault::write_export(&dest, &png)?;
        result["saved_to"] = json!(dest.to_string_lossy());
    }
    Ok(result)
}

fn export_report_tool(vault_dir: &Path, name: &str, args: &Value) -> Result<Value, String> {
    let path = resolve_sheet_path(vault_dir, args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?);
    let dest = get_output_path(vault_dir, args.get("output_path").and_then(Value::as_str).ok_or("missing 'output_path'")?)?;
    if dest == path || (dest.exists() && dest.canonicalize().ok() == path.canonicalize().ok()) {
        return Err("output_path must be different from the source worksheet".into());
    }
    let flag = |name| match args.get(name) {
        Some(value) => value.as_bool().ok_or_else(|| format!("{name} must be a boolean")),
        None => Ok(true),
    };
    let include_plots = flag("include_plots")?;
    let title = args.get("title").map(|v| v.as_str().map(str::to_string).ok_or("title must be a string")).transpose()?;
    let sheet = vault::load(&path)?;
    let base = path.parent().map(Path::to_path_buf);
    let bytes = if name == "export_docx" {
        calcnote::export_docx::export_sheet_docx_in_dir(&sheet,
            &calcnote::export_docx::DocxExportOptions { gost_style: flag("gost_style")?, include_plots, title }, base)?
    } else {
        calcnote::export_pdf::export_sheet_pdf_in_dir(&sheet,
            &calcnote::export_pdf::PdfExportOptions { include_plots, title }, base)?
    };
    vault::write_export(&dest, &bytes)?;
    Ok(json!({ "exported_to": dest.to_string_lossy(), "bytes": bytes.len() }))
}

fn dispatch_tool(vault_dir: &Path, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "render_plot" => render_plot_tool(vault_dir, args),
        "export_docx" | "export_pdf" => export_report_tool(vault_dir, name, args),
        "list_worksheets" => {
            let dir = args
                .get("vault")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_else(|| vault_dir.to_path_buf());
            let files: Vec<String> = vault::list(&dir)
                .into_iter()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect();
            Ok(json!({
                "vault": dir.to_string_lossy(),
                "count": files.len(),
                "files": files
            }))
        }
        "read_worksheet" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let include_images = args.get("include_images").and_then(Value::as_bool).unwrap_or(false);
            let path = resolve_sheet_path(vault_dir, raw);
            let sheet = vault::load(&path)?;
            let mut res = calc_summary_json(&sheet, Some(&path), true, include_images);
            res["path"] = json!(path.to_string_lossy());
            Ok(res)
        }
        "create_worksheet" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let overwrite = args.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
            let path = resolve_sheet_path(vault_dir, raw);
            if path.exists() && !overwrite {
                return Err(format!("Worksheet already exists: {} (set overwrite=true to replace)", path.display()));
            }
            let mut sheet = Sheet::default();
            if let Some(d) = args.get("decimals").and_then(Value::as_u64) {
                sheet.decimals = (d as usize).min(15);
            }
            let mut next_y = 36.0f32;
            if let Some(regs) = args.get("regions").and_then(Value::as_array) {
                for item in regs {
                    let kind = parse_kind(item.get("kind").and_then(Value::as_str))?;
                    let text = item.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                    let x = item.get("x").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(40.0);
                    let y = item.get("y").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(next_y);
                    let id = sheet.add(kind, x, y, &text);
                    if let Some(r) = sheet.get_mut(id) {
                        if let Some(dec) = item.get("decimals").and_then(Value::as_u64) {
                            r.decimals = Some((dec as usize).min(15));
                        }
                        if kind == Kind::Plot {
                            let mut spec = if item.get("plot").and_then(|p| p.get("is_3d")).and_then(Value::as_bool).unwrap_or(false) {
                                PlotSpec::default_3d()
                            } else {
                                PlotSpec::default()
                            };
                            if let Some(patch) = item.get("plot") {
                                apply_plot_patch(&mut spec, patch);
                            }
                            r.plot = Some(spec);
                        }
                    }
                    next_y = y + if kind == Kind::Plot { 280.0 } else { 42.0 };
                }
            }
            let path = vault::save_with_path(&path, &sheet)?;
            let mut res = calc_summary_json(&sheet, Some(&path), true, false);
            res["path"] = json!(path.to_string_lossy());
            Ok(res)
        }
        "add_region" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let path = resolve_sheet_path(vault_dir, raw);
            let mut sheet = vault::load(&path)?;
            let kind = parse_kind(args.get("kind").and_then(Value::as_str))?;
            let text = args.get("text").and_then(Value::as_str).unwrap_or("").to_string();
            let x = args.get("x").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(40.0);
            let y = args.get("y").and_then(Value::as_f64).map(|v| v as f32).unwrap_or_else(|| {
                sheet.regions.iter().map(|r| r.y).fold(0.0f32, f32::max) + 48.0
            });
            let id = sheet.add(kind, x, y, &text);
            if let Some(r) = sheet.get_mut(id) {
                if let Some(dec) = args.get("decimals").and_then(Value::as_u64) {
                    r.decimals = Some((dec as usize).min(15));
                }
                if kind == Kind::Plot {
                    let mut spec = if args.get("plot").and_then(|p| p.get("is_3d")).and_then(Value::as_bool).unwrap_or(false) {
                        PlotSpec::default_3d()
                    } else {
                        PlotSpec::default()
                    };
                    if let Some(patch) = args.get("plot") {
                        apply_plot_patch(&mut spec, patch);
                    }
                    r.plot = Some(spec);
                }
            }
            let path = vault::save_with_path(&path, &sheet)?;
            let calc = model::calculate_in_dir(&sheet, path.parent().map(Path::to_path_buf));
            let r = sheet.get(id).unwrap();
            let rr = calc.results.get(&id);
            let dec = r.decimals.unwrap_or(sheet.decimals);
            Ok(json!({
                "path": path.to_string_lossy(),
                "id": id,
                "x": r.x,
                "y": r.y,
                "text": r.text,
                "result": rr.and_then(|x| region_output(x, dec)),
                "error": rr.and_then(|x| x.error.clone()),
            }))
        }
        "update_region" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let id = args.get("id").and_then(Value::as_u64).ok_or("missing 'id'")?;
            let path = resolve_sheet_path(vault_dir, raw);
            let mut sheet = vault::load(&path)?;
            {
                let r = sheet.get_mut(id).ok_or_else(|| format!("region id {id} not found"))?;
                if let Some(t) = args.get("text").and_then(Value::as_str) {
                    r.text = t.to_string();
                }
                if let Some(x) = args.get("x").and_then(Value::as_f64) {
                    r.x = x as f32;
                }
                if let Some(y) = args.get("y").and_then(Value::as_f64) {
                    r.y = y as f32;
                }
                if let Some(d) = args.get("decimals") {
                    r.decimals = d.as_u64().map(|v| (v as usize).min(15));
                }
                if let Some(dc) = args.get("disable_calc") {
                    r.disable_calc = dc.as_bool();
                }
                if let Some(patch) = args.get("plot") {
                    let spec = r.plot.get_or_insert_with(PlotSpec::default);
                    apply_plot_patch(spec, patch);
                }
            }
            let path = vault::save_with_path(&path, &sheet)?;
            let calc = model::calculate_in_dir(&sheet, path.parent().map(Path::to_path_buf));
            let r = sheet.get(id).unwrap();
            let rr = calc.results.get(&id);
            let dec = r.decimals.unwrap_or(sheet.decimals);
            Ok(json!({
                "path": path.to_string_lossy(),
                "id": id,
                "text": r.text,
                "x": r.x,
                "y": r.y,
                "result": rr.and_then(|x| region_output(x, dec)),
                "error": rr.and_then(|x| x.error.clone()),
            }))
        }
        "delete_region" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let id = args.get("id").and_then(Value::as_u64).ok_or("missing 'id'")?;
            let path = resolve_sheet_path(vault_dir, raw);
            let mut sheet = vault::load(&path)?;
            let before = sheet.regions.len();
            sheet.regions.retain(|r| r.id != id);
            if sheet.regions.len() == before {
                return Err(format!("region id {id} not found"));
            }
            let path = vault::save_with_path(&path, &sheet)?;
            Ok(json!({
                "path": path.to_string_lossy(),
                "deleted_id": id,
                "remaining_regions": sheet.regions.len()
            }))
        }
        "calculate_worksheet" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let path = resolve_sheet_path(vault_dir, raw);
            let sheet = vault::load(&path)?;
            let mut res = calc_summary_json(&sheet, Some(&path), false, false);
            res["path"] = json!(path.to_string_lossy());
            Ok(res)
        }
        "eval_expression" => {
            let stmts = args
                .get("statements")
                .and_then(Value::as_array)
                .ok_or("missing 'statements' array")?;
            let decimals = args.get("decimals").and_then(Value::as_u64).unwrap_or(6).min(15) as usize;
            let mut sheet = Sheet::default();
            sheet.decimals = decimals;
            for (idx, item) in stmts.iter().enumerate() {
                let text = item.as_str().ok_or("each statement must be a string")?;
                sheet.regions.push(Region {
                    id: (idx + 1) as u64,
                    kind: Kind::Math,
                    x: 20.0,
                    y: (idx as f32 + 1.0) * 32.0,
                    text: text.to_string(),
                    plot: None,
                    image: None,
                    width: None,
                    decimals: None,
                    disable_calc: None,
                });
            }
            Ok(calc_summary_json(&sheet, None, true, false))
        }
        "import_file" => {
            let src_raw = args.get("source_path").and_then(Value::as_str).ok_or("missing 'source_path'")?;
            let src = PathBuf::from(src_raw);
            let sheet = vault::load(&src)?;
            let dst = if let Some(d) = args.get("dest_path").and_then(Value::as_str) {
                vault::save_with_path(&resolve_sheet_path(vault_dir, d), &sheet)?
            } else {
                let stem = src.file_stem().unwrap_or_else(|| std::ffi::OsStr::new("Imported"));
                vault::save_new_native(vault_dir, stem, &sheet)?
            };
            let mut res = calc_summary_json(&sheet, Some(&dst), false, false);
            res["source_path"] = json!(src.to_string_lossy());
            res["saved_path"] = json!(dst.to_string_lossy());
            Ok(res)
        }
        "export_xmcd" => {
            let raw = args.get("path").and_then(Value::as_str).ok_or("missing 'path'")?;
            let dest_raw = args.get("dest_path").and_then(Value::as_str).ok_or("missing 'dest_path'")?;
            let split_range_eval = args.get("split_range_eval").and_then(Value::as_bool).unwrap_or(true);
            let path = resolve_sheet_path(vault_dir, raw);
            let sheet = vault::load(&path)?;
            let xml = xmcd::export_xmcd_with_options(&sheet, xmcd::ExportOptions { split_range_eval });
            let dest = PathBuf::from(dest_raw);
            if let Some(parent) = dest.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            std::fs::write(&dest, &xml).map_err(|e| format!("failed to write {}: {e}", dest.display()))?;
            Ok(json!({
                "source_path": path.to_string_lossy(),
                "dest_path": dest.to_string_lossy(),
                "bytes": xml.len(),
                "split_range_eval": split_range_eval
            }))
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

#[cfg(test)]
mod worksheet_save_tests {
    use super::*;

    #[test]
    fn import_and_worksheet_edit_return_the_native_path_they_saved() {
        let root = std::env::temp_dir().join(format!("calcnote-mcp-import-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("beam.sm");
        std::fs::write(&source, b"<worksheet><regions></regions></worksheet>").unwrap();
        let native = root.join("beam.calc");
        vault::save(&native, &Sheet::default()).unwrap();
        let original = std::fs::read(&native).unwrap();

        let import = dispatch_tool(&root, "import_file", &json!({"source_path": source})).unwrap();
        let imported = root.join("beam 1.calc");
        assert_eq!(import["saved_path"], json!(imported));
        assert!(imported.is_file());
        let edit = dispatch_tool(&root, "add_region", &json!({"path": "beam.sm", "kind": "math", "text": "x := 5"})).unwrap();
        let edited = root.join("beam 2.calc");
        assert_eq!(edit["path"], json!(edited));
        assert_eq!(vault::load(&edited).unwrap().regions[0].text, "x := 5");
        assert_eq!(std::fs::read(&native).unwrap(), original);
        for path in [source, native, imported, edited] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}

#[cfg(test)]
mod report_tools_tests {
    use super::*;
    #[test]
    fn report_tools_render_at_the_plot_and_return_trace() {
        let home=std::env::temp_dir().join(format!("calcnote-mcp-reports-{}",std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let mut sheet=Sheet::default();
        sheet.add(Kind::Text,25.0,15.0,"Расчёт π");
        sheet.add(Kind::Math,25.0,60.0,"a := trace(\"factor\", 2)");
        let id=sheet.add(Kind::Plot,25.0,100.0,"");
        sheet.get_mut(id).unwrap().plot.as_mut().unwrap().ys="a*sin(x)".into();
        sheet.add(Kind::Math,25.0,400.0,r#"WRITEBIN("after.bin", "int16", 0, [1]) ="#);
        vault::save(&home.join("sample.calc"),&sheet).unwrap();
        let rendered=dispatch_tool(&home,"render_plot",&json!({
            "path":"sample.calc","region_id":id,"width":320,"height":200,"theme":"dark","output_path":"figure.png"
        })).unwrap();
        let png=xmcd::base64_decode(rendered["png_base64"].as_str().unwrap()).unwrap();
        let image=image::load_from_memory(&png).unwrap();
        assert_eq!((image.width(),image.height()),(320,200));
        assert_eq!(std::fs::read(home.join("figure.png")).unwrap(),png);
        assert!(!home.join("after.bin").exists());
        let calc=dispatch_tool(&home,"calculate_worksheet",&json!({"path":"sample.calc"})).unwrap();
        assert_eq!(calc["trace"][0]["label"],"factor");
        for (name,file,magic) in [("export_docx","report.docx",b"PK".as_slice()),("export_pdf","report.pdf",b"%PDF-1.4".as_slice())] {
            let exported=dispatch_tool(&home,name,&json!({
                "path":"sample.calc","output_path":file,"title":"Расчёт"
            })).unwrap();
            let bytes=std::fs::read(home.join(file)).unwrap();
            assert!(bytes.starts_with(magic));
            assert_eq!(exported["bytes"].as_u64(),Some(bytes.len() as u64));
        }
        std::fs::remove_dir_all(home).unwrap();
    }
}
