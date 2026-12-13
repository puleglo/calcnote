//! Mathcad 15 (`.xmcd`) XML import and export.
//!
//! Provides [`import_xmcd`] and [`export_xmcd`] using a self-contained,
//! zero-dependency XML DOM parser and emitter.

use crate::math::{self, Expr, ProgStmt, Stmt};
use crate::model::{ImageSpec, Kind, PlotSpec, Region, Sheet};
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Read;

const SCALE: f32 = 1.25;

// ---------------------------------------------------------------------------
// Self-contained Base64 + Gzip helpers
// ---------------------------------------------------------------------------

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Decode standard Base64, ignoring any ASCII whitespace.
pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if clean.len() % 4 != 0 {
        return Err(format!("invalid base64 length: {}", clean.len()));
    }

    let val = |b: u8| -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(format!("invalid base64 byte: 0x{b:02x}")),
        }
    };

    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let num_chunks = clean.len() / 4;
    for (idx, chunk) in clean.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == num_chunks;
        let (a, b, c, d) = (chunk[0], chunk[1], chunk[2], chunk[3]);
        if a == b'=' || b == b'=' {
            return Err("invalid base64 padding in first two bytes of quartet".into());
        }
        if (c == b'=' || d == b'=') && !is_last {
            return Err("unexpected base64 padding before end of stream".into());
        }
        if c == b'=' && d != b'=' {
            return Err("invalid base64 padding: '=' must be followed by '='".into());
        }

        let v0 = val(a)?;
        let v1 = val(b)?;
        out.push((v0 << 2) | (v1 >> 4));

        if c != b'=' {
            let v2 = val(c)?;
            out.push(((v1 & 0x0f) << 4) | (v2 >> 2));
            if d != b'=' {
                let v3 = val(d)?;
                out.push(((v2 & 0x03) << 6) | v3);
            }
        }
    }
    Ok(out)
}

/// Encode bytes as standard Base64.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);

        out.push(B64_TABLE[(b0 >> 2) as usize] as char);
        out.push(B64_TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decompress a gzip byte stream.
pub fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("gzip decompression failed: {e}"))?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// Lightweight XML DOM parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct XmlElem {
    pub(crate) name: String,
    pub(crate) attrs: Vec<(String, String)>,
    pub(crate) children: Vec<XmlChild>,
}

#[derive(Debug, Clone)]
pub(crate) enum XmlChild {
    Elem(XmlElem),
    Text(String),
}

impl XmlElem {
    pub(crate) fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key || k.rsplit_once(':').map(|(_, l)| l) == Some(key))
            .map(|(_, v)| v.as_str())
    }

    pub(crate) fn elems(&self) -> impl DoubleEndedIterator<Item = &XmlElem> {
        self.children.iter().filter_map(|c| match c {
            XmlChild::Elem(e) => Some(e),
            XmlChild::Text(_) => None,
        })
    }

    pub(crate) fn child(&self, name: &str) -> Option<&XmlElem> {
        self.elems().find(|e| e.name == name)
    }

    pub(crate) fn find_descendant(&self, name: &str) -> Option<&XmlElem> {
        for e in self.elems() {
            if e.name == name {
                return Some(e);
            }
            if let Some(found) = e.find_descendant(name) {
                return Some(found);
            }
        }
        None
    }

    pub(crate) fn text_content(&self) -> String {
        let mut out = String::new();
        for c in &self.children {
            match c {
                XmlChild::Text(t) => out.push_str(t),
                XmlChild::Elem(e) => out.push_str(&e.text_content()),
            }
        }
        out
    }

    pub(crate) fn direct_text(&self) -> String {
        let mut out = String::new();
        for c in &self.children {
            if let XmlChild::Text(t) = c {
                out.push_str(t);
            }
        }
        out
    }
}

struct XmlParser<'a> {
    src: &'a str,
    b: &'a [u8],
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn new(input: &'a str) -> Self {
        let src = input.strip_prefix('\u{feff}').unwrap_or(input);
        Self { src, b: src.as_bytes(), pos: 0 }
    }

    fn eof(&self) -> bool {
        self.pos >= self.b.len()
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.src[self.pos..].starts_with(pat)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn skip_misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws();
            if self.starts_with("<?") {
                if let Some(end) = self.src[self.pos + 2..].find("?>") {
                    self.pos += 2 + end + 2;
                } else {
                    return Err("unterminated processing instruction".into());
                }
            } else if self.starts_with("<!--") {
                if let Some(end) = self.src[self.pos + 4..].find("-->") {
                    self.pos += 4 + end + 3;
                } else {
                    return Err("unterminated XML comment".into());
                }
            } else if self.starts_with("<!") && !self.starts_with("<![CDATA[") {
                self.pos += 2;
                let mut depth = 0usize;
                while !self.eof() {
                    let ch = self.b[self.pos];
                    self.pos += 1;
                    if ch == b'[' {
                        depth += 1;
                    } else if ch == b']' && depth > 0 {
                        depth -= 1;
                    } else if ch == b'>' && depth == 0 {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn read_name(&mut self) -> Result<&'a str, String> {
        let start = self.pos;
        while !self.eof() {
            let c = self.b[self.pos];
            if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.') || c >= 0x80 {
                let ch_len = self.src[self.pos..].chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
                self.pos += ch_len;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("expected XML name at byte {}", self.pos));
        }
        Ok(&self.src[start..self.pos])
    }

    fn read_attr_value(&mut self) -> Result<String, String> {
        if self.eof() {
            return Err("unexpected EOF in attribute".into());
        }
        let quote = self.b[self.pos];
        if quote != b'"' && quote != b'\'' {
            return Err(format!("expected quote for attribute at byte {}", self.pos));
        }
        self.pos += 1;
        let start = self.pos;
        while !self.eof() && self.b[self.pos] != quote {
            self.pos += 1;
        }
        if self.eof() {
            return Err("unterminated attribute value".into());
        }
        let raw = &self.src[start..self.pos];
        self.pos += 1;
        Ok(decode_entities(raw))
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlElem, String> {
        if depth > 256 {
            return Err("XML nesting too deep".into());
        }
        if !self.starts_with("<") {
            return Err(format!("expected '<' at byte {}", self.pos));
        }
        self.pos += 1;
        let raw_name = self.read_name()?;
        let local_name = strip_ns(raw_name).to_string();
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            if self.starts_with("/>") {
                self.pos += 2;
                return Ok(XmlElem { name: local_name, attrs, children: Vec::new() });
            }
            if self.starts_with(">") {
                self.pos += 1;
                break;
            }
            if self.eof() {
                return Err(format!("unexpected EOF in start tag <{raw_name}>"));
            }
            let attr_name = self.read_name()?.to_string();
            self.skip_ws();
            if !self.starts_with("=") {
                return Err(format!("expected '=' after attribute {attr_name} at byte {}", self.pos));
            }
            self.pos += 1;
            self.skip_ws();
            let val = self.read_attr_value()?;
            attrs.push((attr_name, val));
        }

        let mut children = Vec::new();
        loop {
            if self.eof() {
                return Err(format!("unclosed tag <{raw_name}>"));
            }
            if self.starts_with("</") {
                self.pos += 2;
                let close_raw = self.read_name()?;
                self.skip_ws();
                if !self.starts_with(">") {
                    return Err(format!("expected '>' in closing tag </{close_raw}>"));
                }
                self.pos += 1;
                if strip_ns(close_raw) != local_name {
                    return Err(format!("mismatched closing tag </{close_raw}> for <{raw_name}>"));
                }
                return Ok(XmlElem { name: local_name, attrs, children });
            }
            if self.starts_with("<!--") {
                if let Some(end) = self.src[self.pos + 4..].find("-->") {
                    self.pos += 4 + end + 3;
                } else {
                    return Err("unterminated XML comment".into());
                }
            } else if self.starts_with("<![CDATA[") {
                let start = self.pos + 9;
                if let Some(end) = self.src[start..].find("]]>") {
                    children.push(XmlChild::Text(self.src[start..start + end].to_string()));
                    self.pos = start + end + 3;
                } else {
                    return Err("unterminated CDATA section".into());
                }
            } else if self.starts_with("<?") {
                if let Some(end) = self.src[self.pos + 2..].find("?>") {
                    self.pos += 2 + end + 2;
                } else {
                    return Err("unterminated processing instruction".into());
                }
            } else if self.starts_with("<") {
                children.push(XmlChild::Elem(self.parse_element(depth + 1)?));
            } else {
                let start = self.pos;
                if let Some(rel) = self.src[start..].find('<') {
                    self.pos = start + rel;
                } else {
                    self.pos = self.b.len();
                }
                let raw = &self.src[start..self.pos];
                if !raw.is_empty() {
                    children.push(XmlChild::Text(decode_entities(raw)));
                }
            }
        }
    }
}

fn strip_ns(name: &str) -> &str {
    match name.split_once(':') {
        Some((_, local)) => local,
        None => name,
    }
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            let decoded = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub(crate) fn parse_xml(input: &str) -> Result<XmlElem, String> {
    let mut p = XmlParser::new(input);
    p.skip_misc()?;
    if p.eof() {
        return Err("empty XML document".into());
    }
    p.parse_element(0)
}

// ---------------------------------------------------------------------------
// Import (.xmcd -> Sheet)
// ---------------------------------------------------------------------------

struct BinaryItem {
    encoding: String,
    data_b64: String,
}

fn index_binary_content(ws: &XmlElem) -> HashMap<String, BinaryItem> {
    let mut index = HashMap::new();
    for el in ws.elems() {
        if el.name == "binaryContent" {
            collect_binary_items(el, &mut index);
        }
    }
    if index.is_empty() {
        if let Some(bc) = ws.find_descendant("binaryContent") {
            collect_binary_items(bc, &mut index);
        }
    }
    index
}

fn collect_binary_items(bc: &XmlElem, index: &mut HashMap<String, BinaryItem>) {
    for item in bc.elems() {
        if item.name == "item" {
            if let Some(id) = item.attr("item-id") {
                let encoding = item
                    .attr("content-encoding")
                    .unwrap_or("none")
                    .trim()
                    .to_ascii_lowercase();
                index.insert(
                    id.trim().to_string(),
                    BinaryItem { encoding, data_b64: item.text_content() },
                );
            }
        }
    }
}

fn resolve_binary_bytes(index: &HashMap<String, BinaryItem>, item_idref: &str) -> Option<Vec<u8>> {
    let item = index.get(item_idref.trim())?;
    let raw = base64_decode(&item.data_b64).ok()?;
    let decoded = if item.encoding == "gzip" {
        gunzip(&raw).ok()?
    } else {
        raw
    };
    if decoded.is_empty() {
        return None;
    }
    Some(decoded)
}

fn resolve_binary_png(index: &HashMap<String, BinaryItem>, item_idref: &str) -> Option<String> {
    resolve_binary_bytes(index, item_idref).map(|b| base64_encode(&b))
}

#[derive(Clone, Debug)]
enum TreeVal {
    Num(String),
    Id(String),
    Empty,
}

#[derive(Clone, Debug)]
struct TreeNode {
    op: u16,
    val: Option<TreeVal>,
    children: Vec<u8>,
}

fn format_tree_id(raw: &str) -> String {
    if let Some((base, sub)) = raw.split_once('.') {
        let base = sanitize_ident_part(base);
        let sub = sanitize_ident_part(sub);
        if !base.is_empty() && !sub.is_empty() {
            return if !sub.contains('_') {
                format!("{base}_{sub}")
            } else {
                format!("{base}.{sub}")
            };
        }
    }
    sanitize_ident_part(raw)
}

fn format_tree_expr(
    nid: u8,
    nodes: &HashMap<u8, TreeNode>,
    min_prec: u8,
) -> Option<String> {
    let node = nodes.get(&nid)?;
    let ch = &node.children;
    let (s, prec) = match node.op {
        0x0f02 => match node.val.as_ref()? {
            TreeVal::Num(n) => (n.clone(), 7),
            TreeVal::Id(id) => (format_tree_id(id), 7),
            TreeVal::Empty => return None,
        },
        0x0f00 => return None,
        0x708e if ch.len() == 1 => {
            return format_tree_expr(ch[0], nodes, min_prec);
        }
        0xce12 if ch.len() >= 2 => {
            let callee = format_tree_expr(ch[0], nodes, 7)?;
            let mut args = Vec::with_capacity(ch.len() - 1);
            for &c in &ch[1..] {
                args.push(format_tree_expr(c, nodes, 0)?);
            }
            (format!("{callee}({})", args.join(", ")), 7)
        }
        0x4b95 if ch.len() == 1 => {
            let inner = format_tree_expr(ch[0], nodes, 5)?;
            (format!("-{inner}"), 4)
        }
        0xc789 if ch.len() == 2 => {
            let l = format_tree_expr(ch[0], nodes, 2)?;
            let r = format_tree_expr(ch[1], nodes, 2)?;
            (format!("{l} + {r}"), 2)
        }
        0xca06 if ch.len() == 2 => {
            let l = format_tree_expr(ch[0], nodes, 3)?;
            let r = format_tree_expr(ch[1], nodes, 3)?;
            (format!("{l} * {r}"), 3)
        }
        0xcc05 if ch.len() == 2 => {
            let l = format_tree_expr(ch[0], nodes, 6)?;
            let r = format_tree_expr(ch[1], nodes, 5)?;
            (format!("{l}^{r}"), 5)
        }
        _ => return None,
    };
    if prec < min_prec {
        Some(format!("({s})"))
    } else {
        Some(s)
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Extract `(x, ys, xmin, xmax)` from a decompressed Mathcad 15 binary plot `tree` block.
fn decode_plot_tree(raw: &[u8]) -> Option<(String, String, String, String)> {
    let idx = find_subslice(raw, b"tree")?;
    let end = find_subslice(&raw[idx..], b"d2_graph_format").map(|e| idx + e)?;
    let sub = &raw[idx..end];
    if sub.len() < 29 {
        return None;
    }

    let mut nodes: HashMap<u8, TreeNode> = HashMap::new();
    let mut parent_links: Vec<(u8, u8)> = Vec::new();
    let mut pos = 21usize;
    while pos + 8 <= sub.len() {
        if sub[pos + 1] != 0x32 || sub[pos + 4] != 0 || sub[pos + 5] != 0 {
            pos += 1;
            continue;
        }
        let nid = sub[pos];
        let op = u16::from_le_bytes([sub[pos + 2], sub[pos + 3]]);
        let flags = sub[pos + 6];
        let par = sub[pos + 7];
        pos += 8;
        let val = if op == 0x0f02 {
            if pos + 2 <= sub.len() && sub[pos] == 0 && sub[pos + 1] == 0 {
                pos += 2;
            }
            let is_num = (flags & 0x10) != 0;
            let (clen, start) = if is_num && pos + 3 <= sub.len() {
                (sub[pos + 2] as usize, pos + 3)
            } else if !is_num && pos + 2 <= sub.len() {
                (sub[pos + 1] as usize, pos + 2)
            } else {
                break;
            };
            let byte_end = start.saturating_add(clen * 2);
            if byte_end > sub.len() {
                break;
            }
            let units: Vec<u16> = sub[start..byte_end]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            pos = byte_end;
            let s = String::from_utf16_lossy(&units);
            Some(if is_num { TreeVal::Num(s) } else { TreeVal::Id(s) })
        } else if op == 0x0f00 {
            Some(TreeVal::Empty)
        } else {
            None
        };
        nodes.insert(nid, TreeNode { op, val, children: Vec::new() });
        parent_links.push((par, nid));
    }
    for (par, nid) in parent_links {
        if let Some(p) = nodes.get_mut(&par) {
            p.children.push(nid);
        }
    }

    // Node 6 (0xc119) has [y_axes_container, x_axis_container].
    let root_ch = &nodes.get(&6)?.children;
    let y_axes = nodes.get(root_ch.first()?)?;
    let x_axis = nodes.get(root_ch.get(1)?)?;

    // Collect non-empty Y trace expressions across left/right Y axes (children after limits).
    let mut ys = Vec::new();
    for &axis_id in &y_axes.children {
        if let Some(axis_node) = nodes.get(&axis_id) {
            for &trace_id in axis_node.children.iter().skip(1) {
                if let Some(expr) = format_tree_expr(trace_id, &nodes, 0) {
                    if !expr.is_empty() {
                        ys.push(expr);
                    }
                }
            }
        }
    }

    // X axis: [limits_container, x_expr...]
    let x_expr = x_axis
        .children
        .get(1)
        .and_then(|&id| format_tree_expr(id, &nodes, 0))
        .unwrap_or_default();

    let (mut xmin, mut xmax) = (String::new(), String::new());
    if let Some(lim_cont) = x_axis.children.first().and_then(|id| nodes.get(id)) {
        if let Some(pair) = lim_cont.children.first().and_then(|id| nodes.get(id)) {
            // Pair stores [hi, lo].
            if let Some(&hi_id) = pair.children.first() {
                xmax = format_tree_expr(hi_id, &nodes, 0).unwrap_or_default();
            }
            if let Some(&lo_id) = pair.children.get(1) {
                xmin = format_tree_expr(lo_id, &nodes, 0).unwrap_or_default();
            }
        }
    }

    if ys.is_empty() || x_expr.is_empty() {
        return None;
    }
    Some((x_expr, ys.join("; "), xmin, xmax))
}

fn collect_regions<'a>(container: &'a XmlElem, out: &mut Vec<&'a XmlElem>) {
    for el in container.elems() {
        match el.name.as_str() {
            "region" => out.push(el),
            "area" | "regions" => collect_regions(el, out),
            _ => {}
        }
    }
}

struct RawRegion {
    left: f32,
    align_y: f32,
    kind: Kind,
    text: String,
    plot: Option<PlotSpec>,
    image: Option<ImageSpec>,
    width: Option<f32>,
    decimals: Option<usize>,
    disable_calc: Option<bool>,
}

// Serialized Mathcad matrix GUID in Contents (shared by input tables and imports).
const TABLE_GUID: &[u8] = &[
    0, 0x54, 0x8c, 0xc9, 0x31, 0x63, 0xd0, 0x11,
    0xa6, 0x8d, 0, 0xa0, 0x24, 0xcf, 5, 0xd1,
];

fn ole_u32(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?) as usize)
}

// MFC CString: a short byte length, or the Unicode sentinel followed by a length.
fn ole_string(bytes: &[u8], pos: &mut usize) -> Option<String> {
    let wide = bytes.get(*pos..pos.checked_add(3)?) == Some(&[0xff, 0xfe, 0xff]);
    if wide { *pos += 3; }
    let first = *bytes.get(*pos)?;
    *pos += 1;
    let len = if first == 255 {
        let n = u16::from_le_bytes(bytes.get(*pos..pos.checked_add(2)?)?.try_into().ok()?);
        *pos += 2;
        if n == 65535 { let n = ole_u32(bytes, *pos)?; *pos += 4; n } else { n as usize }
    } else { first as usize };
    let end = pos.checked_add(len.checked_mul(if wide { 2 } else { 1 })?)?;
    let data = bytes.get(*pos..end)?;
    *pos = end;
    if wide {
        String::from_utf16(&data.chunks_exact(2).map(|v| u16::from_le_bytes([v[0], v[1]])).collect::<Vec<_>>()).ok()
    } else { Some(data.iter().map(|&b| char::from(b)).collect()) }
}

fn table_literal(cells: &[String], rows: usize, cols: usize) -> String {
    format!("[{}]", (0..rows).map(|r|
        (0..cols).map(|c| cells[c * rows + r].as_str()).collect::<Vec<_>>().join(", ")
    ).collect::<Vec<_>>().join("; "))
}

fn decode_input_table(bytes: &[u8]) -> Option<String> {
    let start = bytes.windows(TABLE_GUID.len()).position(|v| v == TABLE_GUID)?;
    let b = bytes.get(start + TABLE_GUID.len()..)?;
    if (ole_u32(b, 0)?, ole_u32(b, 4)?, ole_u32(b, 8)?) != (1, 1, 8) { return None; }
    let ty = ole_u32(b, 12)?;
    let cols = ole_u32(b, 24)?.checked_add(1)?;
    let rows = ole_u32(b, 28)?.checked_add(1)?;
    let count = rows.checked_mul(cols)?;
    if count > 1_000_000 || count != ole_u32(b, 32)? { return None; }
    let end = 36usize.checked_add(count.checked_mul(8)?)?;
    let data = b.get(36..end)?;
    let mut cells = Vec::with_capacity(count);
    match ty {
        2 => for cell in data.chunks_exact(8) {
            let value = f64::from_le_bytes(cell.try_into().ok()?);
            if !value.is_finite() { return None; }
            cells.push(value.to_string());
        },
        1 => {
            // String arrays retain an eight-byte placeholder per cell, then CStrings.
            let mut pos = end.checked_add(1)?;
            for _ in 0..count {
                cells.push(serde_json::to_string(&ole_string(b, &mut pos)?).ok()?);
            }
        }
        _ => return None,
    }
    Some(table_literal(&cells, rows, cols))
}

fn decode_component_table(bytes: &[u8], base: &std::path::Path, file_read: bool) -> Option<String> {
    use calamine::Reader;
    use std::io::Cursor;
    let offset = bytes.windows(8).position(|v| v == b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")?;
    let slice = bytes.get(offset..)?;
    let mut compound = cfb::CompoundFile::open(Cursor::new(slice)).ok()?;
    if compound.exists("/Workbook") || compound.exists("/Book") {
        let mut workbook = calamine::Xls::new(Cursor::new(slice)).ok()?;
        let name = workbook.sheet_names().first()?.clone();
        let range = workbook.worksheet_range(&name).ok()?;
        let (rows, cols) = range.get_size();
        if rows == 0 || cols == 0 || rows.checked_mul(cols)? > 1_000_000 { return None; }
        let mut cells = Vec::with_capacity(rows * cols);
        for c in 0..cols { for r in 0..rows {
            use calamine::Data;
            cells.push(match range.get((r, c))? {
                Data::Float(v) if v.is_finite() => v.to_string(),
                Data::Int(v) => v.to_string(),
                Data::String(v) => serde_json::to_string(v).ok()?,
                Data::Empty => "0".into(),
                Data::Bool(v) => u8::from(*v).to_string(),
                _ => return None,
            });
        }}
        return Some(table_literal(&cells, rows, cols));
    }
    let mut contents = Vec::new();
    compound.open_stream("/Contents").ok()?.take(16 * 1024 * 1024).read_to_end(&mut contents).ok()?;
    if file_read {
        let filename = if let Some(start) = contents.windows(TABLE_GUID.len()).position(|v| v == TABLE_GUID) {
            let b = contents.get(start + 16..)?;
            if ole_u32(b, 12)? == 2 { return decode_input_table(&contents); }
            let mut pos = 36usize.checked_add(ole_u32(b, 32)?.checked_mul(8)?)?.checked_add(1)?;
            ole_string(b, &mut pos)?
        } else {
            // Legacy File Read Contents: fixed configuration followed by a CString.
            if contents.get(..4)? != [0, 0, 11, 0] { return None; }
            ole_string(&contents, &mut 66)?
        };
        let path = base.join(filename.replace('\\', "/"));
        if !path.is_file() { return None; }
        let path = path.canonicalize().ok()?;
        return Some(format!("READPRN({})", serde_json::to_string(&path.to_string_lossy()).ok()?));
    }
    decode_input_table(&contents)
}

/// Import a Mathcad 15 `.xmcd` XML string into a [`Sheet`].
pub fn import_xmcd(xml: &str) -> Result<Sheet, String> {
    import_xmcd_with_base(xml, std::path::Path::new("."))
}

/// Import with a worksheet directory for resolving File Read component paths.
pub fn import_xmcd_with_base(xml: &str, base: &std::path::Path) -> Result<Sheet, String> {
    let root = parse_xml(xml)?;
    let ws = if root.name == "worksheet" {
        &root
    } else {
        root.find_descendant("worksheet")
            .ok_or_else(|| "missing <worksheet> root element".to_string())?
    };

    let mut decimals = 3usize;
    let mut origin: Option<String> = None;
    if let Some(settings) = ws.child("settings") {
        if let Some(general) = settings.find_descendant("general") {
            if let Some(p) = general.attr("precision").and_then(|v| v.parse::<usize>().ok()) {
                decimals = p.min(15);
            }
        }
        if let Some(biv) = settings.find_descendant("builtInVariables") {
            if let Some(ao) = biv.attr("array-origin").map(str::trim) {
                if !ao.is_empty() && ao != "0" {
                    origin = Some(ao.to_string());
                }
            }
        }
    }

    let binary_index = index_binary_content(ws);

    let regions_el = ws
        .child("regions")
        .or_else(|| ws.find_descendant("regions"))
        .ok_or_else(|| "missing <regions> element".to_string())?;

    let mut reg_elems = Vec::new();
    collect_regions(regions_el, &mut reg_elems);

    let mut raw = Vec::new();
    for reg in reg_elems {
        let left = reg.attr("left").and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(0.0);
        let top = reg.attr("top").and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(0.0);
        let align_y = reg
            .attr("align-y")
            .and_then(|s| s.trim().parse::<f32>().ok())
            .unwrap_or(top);
        let width_opt = reg
            .attr("width")
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0);
        let width = width_opt.unwrap_or(300.0);
        let height = reg
            .attr("height")
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(190.0);

        let rendering_idref = reg.child("rendering").and_then(|r| r.attr("item-idref"));
        let content = reg.elems().find(|c| c.name != "rendering");
        let Some(c) = content else { continue };
        match c.name.as_str() {
            "math" => {
                // Ellipses in <real> are explanatory formulas, not numeric input.
                fn has_ellipsis(e: &XmlElem) -> bool {
                    (matches!(e.name.as_str(), "real" | "id") && matches!(e.text_content().trim(), "..." | "?")) || e.elems().any(has_ellipsis)
                }
                let display_only = has_ellipsis(c);
                let text = math_region_to_text(c);
                if !text.is_empty() {
                    let disable_calc = if display_only { Some(true) } else { c
                        .attr("disable-calc")
                        .map(|v| v.trim().eq_ignore_ascii_case("true"))
                        .filter(|&b| b) };
                    let reg_decimals = c
                        .find_descendant("resultFormat")
                        .and_then(|rf| rf.attr("precision"))
                        .and_then(|p| p.trim().parse::<usize>().ok())
                        .map(|p| p.min(15));
                    raw.push(RawRegion {
                        left,
                        align_y,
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
            "text" => {
                let text = text_region_to_markdown(c);
                let locked = c.attr("lock-width") == Some("true")
                    || c.attr("use-page-width") == Some("true");
                raw.push(RawRegion {
                    left,
                    align_y,
                    kind: Kind::Text,
                    text,
                    plot: None,
                    image: None,
                    width: if locked { width_opt.map(|w| w * SCALE) } else { None },
                    decimals: None,
                    disable_calc: None,
                });
            }
            "plot" => {
                let preview_png_b64 =
                    rendering_idref.and_then(|idref| resolve_binary_png(&binary_index, idref));
                let raw_item = c
                    .attr("item-idref")
                    .and_then(|idref| binary_index.get(idref.trim()));
                let decoded = c
                    .attr("item-idref")
                    .and_then(|idref| resolve_binary_bytes(&binary_index, idref))
                    .and_then(|bytes| decode_plot_tree(&bytes));
                let (x, ys, xmin, xmax) = decoded.unwrap_or_else(|| {
                    (String::new(), String::new(), String::new(), String::new())
                });
                let spec = PlotSpec {
                    x,
                    ys,
                    xmin,
                    xmax,
                    w: (width * SCALE).clamp(240.0, 640.0),
                    h: (height * SCALE).clamp(160.0, 420.0),
                    preview_png_b64,
                    xmcd_item_b64: raw_item.map(|i| i.data_b64.clone()),
                    xmcd_item_encoding: raw_item.map(|i| i.encoding.clone()),
                    ..PlotSpec::default()
                };
                raw.push(RawRegion {
                    left,
                    align_y,
                    kind: Kind::Plot,
                    text: String::new(),
                    plot: Some(spec),
                    image: None,
                    width: None,
                    decimals: None,
                    disable_calc: None,
                });
            }
            "picture" | "ole" => {
                let png_el = c.child("png").or_else(|| c.find_descendant("png"));
                let disp_w = png_el
                    .and_then(|p| p.attr("display-width"))
                    .and_then(|s| s.trim().parse::<f32>().ok())
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(width);
                let disp_h = png_el
                    .and_then(|p| p.attr("display-height"))
                    .and_then(|s| s.trim().parse::<f32>().ok())
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(height);
                let item_ref = png_el.and_then(|p| p.attr("item-idref")).or(rendering_idref);
                if let Some(png_b64) =
                    item_ref.and_then(|idref| resolve_binary_png(&binary_index, idref))
                {
                    raw.push(RawRegion {
                        left,
                        align_y,
                        kind: Kind::Image,
                        text: String::new(),
                        plot: None,
                        image: Some(ImageSpec { png_b64, w: disp_w * SCALE, h: disp_h * SCALE }),
                        width: None,
                        decimals: None,
                        disable_calc: None,
                    });
                } else if c.name == "picture" {
                    raw.push(RawRegion {
                        left,
                        align_y,
                        kind: Kind::Text,
                        text: "[Image]".into(),
                        plot: None,
                        image: None,
                        width: width_opt.map(|w| w * SCALE),
                        decimals: None,
                        disable_calc: None,
                    });
                }
            }
            "component" => {
                let preview_png_b64 =
                    rendering_idref.and_then(|idref| resolve_binary_png(&binary_index, idref));
                let clsid = c.attr("clsid-buddy").unwrap_or("").trim();
                let is_3d_graph = clsid.eq_ignore_ascii_case("62e334b8-fdda-4b2b-9bb4-48def95f2af1")
                    || clsid.eq_ignore_ascii_case("013500e0-1122-11db-9380-000d56c6051a");
                let table = c.child("outputs")
                    .filter(|o| o.elems().count() == 1)
                    .and_then(|o| o.elems().next())
                    .filter(|o| o.name == "id")
                    .and_then(|o| {
                        let name = emit_expr(o).0;
                        let bytes = resolve_binary_bytes(&binary_index, c.attr("item-idref")?)?;
                        Some(format!("{name} := {}", decode_component_table(&bytes, base, ["577d93c8-ea65-4d05-b631-401168b146e4", "125988ef-69be-402d-b28c-6e05f87b4609"].iter().any(|id| clsid.eq_ignore_ascii_case(id)))?))
                    });
                if let Some(text) = table {
                    raw.push(RawRegion {
                        left, align_y, kind: Kind::Math, text, plot: None, image: None,
                        width: None, decimals: None,
                        disable_calc: c.attr("disable-calc").map(|v| v == "true"),
                    });
                } else if is_3d_graph {
                    let input_expr = c
                        .child("inputs")
                        .and_then(|inp| inp.elems().next())
                        .map(|el| emit_expr(el).0)
                        .unwrap_or_default();
                    let spec = PlotSpec {
                        ys: input_expr,
                        w: (width * SCALE).clamp(320.0, 640.0),
                        h: (height * SCALE).clamp(240.0, 460.0),
                        preview_png_b64,
                        ..PlotSpec::default_3d()
                    };
                    raw.push(RawRegion {
                        left,
                        align_y,
                        kind: Kind::Plot,
                        text: String::new(),
                        plot: Some(spec),
                        image: None,
                        width: None,
                        decimals: None,
                        disable_calc: None,
                    });
                } else if let Some(png_b64) = preview_png_b64 {
                    raw.push(RawRegion {
                        left,
                        align_y,
                        kind: Kind::Image,
                        text: String::new(),
                        plot: None,
                        image: Some(ImageSpec { png_b64, w: width * SCALE, h: height * SCALE }),
                        width: None,
                        decimals: None,
                        disable_calc: None,
                    });
                }
            }
            _ => {}
        }
    }

    // Sort by Mathcad's baseline (`align-y`), then `left`.
    // Cluster regions whose `align-y` differs by <= 2.5pt onto a single `y`
    // so `Sheet::order()` (which sorts by `y`, then `x`) evaluates them
    // strictly left-to-right even when a tall fraction has a smaller `top`.
    raw.sort_by(|a, b| {
        a.align_y
            .partial_cmp(&b.align_y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.left.partial_cmp(&b.left).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut sheet = Sheet { version: 1, decimals, regions: Vec::with_capacity(raw.len() + 1), cache: None };
    let mut row_anchor_ay: Option<f32> = None;
    let mut row_y = 0.0f32;
    let mut min_y = f32::INFINITY;

    let mut converted = Vec::with_capacity(raw.len());
    for r in raw {
        let same_row = row_anchor_ay.map(|ay| (r.align_y - ay).abs() <= 2.5).unwrap_or(false);
        if !same_row {
            row_anchor_ay = Some(r.align_y);
            // Keep `y` monotonic with `align_y` while staying close to `top`.
            let candidate = ((r.align_y - 6.0).max(0.0) * SCALE).round();
            row_y = candidate.max(row_y);
        }
        let x = (r.left * SCALE).max(0.0).round();
        let y = row_y;
        min_y = min_y.min(y);
        converted.push((r, x, y));
    }

    let mut next_id = 1u64;
    let shift = if origin.is_some() && min_y < 24.0 { 24.0 } else { 0.0 };
    if let Some(ao) = origin {
        sheet.regions.push(Region {
            id: next_id,
            kind: Kind::Math,
            x: 20.0,
            y: 4.0,
            text: format!("ORIGIN := {ao}"),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        next_id += 1;
    }
    for (r, x, y) in converted {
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

fn unwrap_provenance(mut el: &XmlElem) -> &XmlElem {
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

fn math_region_to_text(math_el: &XmlElem) -> String {
    let Some(first) = math_el.elems().find(|c| c.name != "resultFormat") else {
        return String::new();
    };
    let node = unwrap_provenance(first);
    stmt_to_text(node)
}

fn stmt_to_text(node: &XmlElem) -> String {
    let node = unwrap_provenance(node);
    match node.name.as_str() {
        "define" | "globalDefine" => {
            let kids: Vec<&XmlElem> = node.elems().collect();
            if kids.len() < 2 {
                return kids.first().map(|k| expr_str(k)).unwrap_or_default();
            }
            let lhs = unwrap_provenance(kids[0]);
            let rhs = unwrap_provenance(kids[1]);
            let lhs_text = match lhs.name.as_str() {
                "function" => format_fn_header(lhs),
                _ => expr_str(lhs),
            };
            if rhs.name == "eval" {
                let (inner, unit) = extract_eval(rhs);
                if let Some(u) = unit {
                    format!("{lhs_text} := {inner} = {u}")
                } else {
                    format!("{lhs_text} := {inner} =")
                }
            } else {
                format!("{lhs_text} := {}", expr_str(rhs))
            }
        }
        "eval" => {
            if let Some(inner) = node.elems().map(unwrap_provenance).find(|e| e.name == "symEval") {
                return symbolic_stmt_to_text(inner, expr_str);
            }
            let (inner, unit) = extract_eval(node);
            if let Some(u) = unit {
                format!("{inner} = {u}")
            } else {
                format!("{inner} =")
            }
        }
        "symEval" => symbolic_stmt_to_text(node, expr_str),
        _ => expr_str(node),
    }
}

pub(crate) fn symbolic_stmt_to_text(node: &XmlElem, expression: fn(&XmlElem) -> String) -> String {
    fn symbolic_calculus(node: &mut XmlElem) {
        if node.name == "apply"
            && let Some(XmlChild::Elem(operator)) = node.children.iter_mut().find(|c| matches!(c, XmlChild::Elem(_)))
        {
            match operator.name.as_str() {
                "integral" => operator.name = "symbolicIntegral".into(),
                "derivative" => operator.name = "symbolicDerivative".into(),
                _ => {}
            }
        }
        for child in &mut node.children {
            if let XmlChild::Elem(child) = child { symbolic_calculus(child); }
        }
    }
    fn sequence<'a>(node: &'a XmlElem, out: &mut Vec<&'a XmlElem>) {
        let node = unwrap_provenance(node);
        if matches!(node.name.as_str(), "sequence" | "command" | "args" | "arguments" | "argument") {
            for child in node.elems() { sequence(child, out); }
        } else if node.name != "placeholder" {
            out.push(node);
        }
    }

    fn command(node: &XmlElem, expression: fn(&XmlElem) -> String) -> Option<String> {
        let mut parts = Vec::new();
        let mut prefix = None;
        if node.name == "keyword" {
            prefix = node.attr("name").or_else(|| node.attr("keyword")).map(str::to_string)
                .or_else(|| {
                    let name = node.direct_text();
                    (!name.trim().is_empty()).then(|| name.trim().to_string())
                });
            for child in node.elems() { sequence(child, &mut parts); }
        } else {
            sequence(node, &mut parts);
        }
        if let [only] = parts.as_slice() && only.name == "keyword" {
            return command(only, expression);
        }
        let mut tokens = Vec::new();
        tokens.extend(prefix);
        tokens.extend(parts.into_iter().map(expression));
        (!tokens.is_empty()).then(|| tokens.join(", "))
    }

    let Some(lhs) = node.elems().map(unwrap_provenance).find(|e| {
        !matches!(e.name.as_str(), "command" | "symEvalModifiers" | "keyword" | "symResult" | "result")
    }) else { return String::new(); };
    let nested = lhs.name == "symEval";
    let mut source = if nested { symbolic_stmt_to_text(lhs, expression) } else {
        let mut lhs = lhs.clone();
        symbolic_calculus(&mut lhs);
        format!("{} ->", expression(&lhs))
    };
    let mut items = Vec::new();
    for modifier in node.elems().map(unwrap_provenance) {
        match modifier.name.as_str() {
            "command" | "keyword" => items.extend(command(modifier, expression)),
            "symEvalModifiers" => {
                items.extend(modifier.elems().filter_map(|m| command(m, expression)));
            }
            _ => {}
        }
    }
    if !items.is_empty() {
        source.push_str(if nested && !source.ends_with("->") { "; " } else { " " });
        source.push_str(&items.join("; "));
    }
    source
}

fn extract_eval(eval_el: &XmlElem) -> (String, Option<String>) {
    let mut expr_node = None;
    let mut unit = None;
    for k in eval_el.elems() {
        match k.name.as_str() {
            "result" => {}
            "unitOverride" => {
                if let Some(u_node) = k.elems().next() {
                    let u_node = unwrap_provenance(u_node);
                    if u_node.name != "placeholder" {
                        let ut = expr_str(u_node);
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
    let inner = expr_node.map(expr_str).unwrap_or_else(|| "0".into());
    (inner, unit)
}

fn format_fn_header(fn_el: &XmlElem) -> String {
    let mut kids = fn_el.elems();
    let name = kids.next().map(expr_str).unwrap_or_else(|| "f".into());
    let mut params = Vec::new();
    for k in kids {
        if k.name == "boundVars" {
            for v in k.elems() {
                params.push(expr_str(v));
            }
        } else {
            params.push(expr_str(k));
        }
    }
    format!("{name}({})", params.join(", "))
}

fn sanitize_ident_part(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.trim().chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '\'' | '.' | '°' | '∞') {
            out.push(c);
        } else if c.is_whitespace() || c == '-' || c == ',' {
            out.push('_');
        }
    }
    out
}

fn format_id(el: &XmlElem) -> String {
    let raw_base = el.direct_text();
    let base = sanitize_ident_part(&raw_base);
    let base = if base.is_empty() { "x".to_string() } else { base };
    if let Some(sub_raw) = el.attr("subscript") {
        let sub = sanitize_ident_part(sub_raw);
        if !sub.is_empty() {
            if !sub.contains('_') {
                return format!("{base}_{sub}");
            } else {
                return format!("{base}.{sub}");
            }
        }
    }
    base
}

fn expr_str(el: &XmlElem) -> String {
    emit_expr(el).0
}

fn wrap_if(p: (String, u8), min_prec: u8) -> String {
    if p.1 < min_prec {
        format!("({})", p.0)
    } else {
        p.0
    }
}

/// Returns `(rendered_expression, precedence)` where precedence is:
/// 0: logical/range/seq, 1: cmp, 2: add/sub, 3: mul/div, 4: unary, 5: pow, 6: postfix, 7: atom.
pub(crate) fn emit_expr(el: &XmlElem) -> (String, u8) {
    let el = unwrap_provenance(el);
    match el.name.as_str() {
        "id" => (format_id(el), 7),
        "real" => {
            let t = el.text_content();
            let t = t.trim();
            (if t.is_empty() { "0".into() } else { t.to_string() }, 7)
        }
        "imag" => {
            let t = el.text_content();
            let t = t.trim();
            let coefficient = t.strip_suffix(['i', 'j']).unwrap_or(t).trim();
            let coefficient = match coefficient {
                "" | "+" => "1",
                "-" => "-1",
                value => value,
            };
            (format!("{coefficient}i"), if coefficient.starts_with('-') { 4 } else { 7 })
        }
        "str" => (math::quote_string(&el.text_content()), 7),
        "placeholder" => ("0".into(), 7),
        "parens" => {
            let inner: Vec<String> = el.elems().map(expr_str).collect();
            (format!("({})", inner.join(", ")), 7)
        }
        "sequence" => {
            let items: Vec<String> = el.elems().map(expr_str).collect();
            (items.join(", "), 0)
        }
        "matrix" => {
            let rows = el.attr("rows").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            let cols = el.attr("cols").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            let elems: Vec<String> =
                el.elems().filter(|k| k.name != "display").map(expr_str).collect();
            if elems.is_empty() {
                return ("[]".into(), 7);
            }
            if rows == 0 || cols == 0 || rows * cols != elems.len() {
                return (format!("[{}]", elems.join("; ")), 7);
            }
            if cols == 1 {
                return (format!("[{}]", elems.join("; ")), 7);
            }
            if rows == 1 {
                return (format!("[{}]", elems.join(", ")), 7);
            }
            // Mathcad `.xmcd` `<ml:matrix>` stores elements in column-major order:
            // element (r, c) is at flat index `c * rows + r`.
            let mut row_strs = Vec::with_capacity(rows);
            for r in 0..rows {
                let mut col_strs = Vec::with_capacity(cols);
                for c in 0..cols {
                    col_strs.push(elems[c * rows + r].as_str());
                }
                row_strs.push(col_strs.join(", "));
            }
            (format!("[{}]", row_strs.join("; ")), 7)
        }
        "range" => {
            let kids: Vec<&XmlElem> = el.elems().collect();
            match kids.as_slice() {
                [lo, hi] => {
                    let lo = unwrap_provenance(lo);
                    if lo.name == "sequence" {
                        let seq: Vec<String> = lo.elems().map(expr_str).collect();
                        if seq.len() >= 2 {
                            return (format!("{}, {} .. {}", seq[0], seq[1], expr_str(hi)), 0);
                        }
                    }
                    (format!("{} .. {}", expr_str(lo), expr_str(hi)), 0)
                }
                [a, b, c] => (format!("{}, {} .. {}", expr_str(a), expr_str(b), expr_str(c)), 0),
                _ => {
                    let parts: Vec<String> = kids.iter().map(|k| expr_str(k)).collect();
                    (parts.join(" .. "), 0)
                }
            }
        }
        "program" => emit_program(el),
        "apply" => emit_apply(el),
        "lambda" => {
            let kids: Vec<&XmlElem> = el.elems().collect();
            if let Some(body) = kids.last() {
                emit_expr(body)
            } else {
                ("0".into(), 7)
            }
        }
        "localDefine" => {
            let kids: Vec<&XmlElem> = el.elems().collect();
            if kids.len() >= 2 {
                (format!("{} <- {}", expr_str(kids[0]), expr_str(kids[1])), 0)
            } else {
                ("0".into(), 7)
            }
        }
        "function" => (format_fn_header(el), 7),
        _ => {
            let t = el.text_content();
            let t = t.trim();
            if !t.is_empty() {
                (t.to_string(), 7)
            } else {
                ("0".into(), 7)
            }
        }
    }
}

fn emit_program(prog: &XmlElem) -> (String, u8) {
    let mut stmts = Vec::new();
    for k in prog.elems() {
        stmts.push(program_stmt_str(k));
    }
    if stmts.is_empty() {
        ("0".into(), 7)
    } else {
        (format!("prog({})", stmts.join("; ")), 7)
    }
}

fn program_body_str(el: &XmlElem) -> String {
    let el = unwrap_provenance(el);
    if el.name == "program" {
        emit_program(el).0
    } else {
        program_stmt_str(el)
    }
}

fn program_stmt_str(el: &XmlElem) -> String {
    let k = unwrap_provenance(el);
    match k.name.as_str() {
        "localDefine" => {
            let sub: Vec<&XmlElem> = k.elems().collect();
            if sub.len() >= 2 {
                format!("{} <- {}", expr_str(sub[0]), expr_str(sub[1]))
            } else {
                sub.first().map(|x| expr_str(x)).unwrap_or_else(|| "0".into())
            }
        }
        "ifThen" => {
            let sub: Vec<&XmlElem> = k.elems().collect();
            if sub.len() >= 2 {
                format!("if({}, {})", expr_str(sub[0]), program_body_str(sub[1]))
            } else {
                "0".into()
            }
        }
        "otherwise" => {
            let sub: Vec<&XmlElem> = k.elems().collect();
            match sub.len() {
                0 => "otherwise(0)".into(),
                1 => format!("otherwise({})", program_body_str(sub[0])),
                _ => {
                    let parts: Vec<String> = sub.iter().map(|s| program_stmt_str(s)).collect();
                    format!("otherwise(prog({}))", parts.join("; "))
                }
            }
        }
        "for" => {
            let sub: Vec<&XmlElem> = k.elems().collect();
            if sub.len() >= 3 {
                format!(
                    "for({}, {}, {})",
                    expr_str(sub[0]),
                    expr_str(sub[1]),
                    program_body_str(sub[2])
                )
            } else {
                "0".into()
            }
        }
        "while" => {
            let sub: Vec<&XmlElem> = k.elems().collect();
            if sub.len() >= 2 {
                format!("while({}, {})", expr_str(sub[0]), program_body_str(sub[1]))
            } else {
                "0".into()
            }
        }
        "return" => {
            if let Some(v) = k.elems().next() {
                format!("return({})", expr_str(v))
            } else {
                "return(0)".into()
            }
        }
        "tryCatch" => {
            let sub: Vec<&XmlElem> = k.elems().collect();
            if sub.len() >= 2 {
                format!("on_error({}, {})", program_body_str(sub[0]), program_body_str(sub[1]))
            } else if let Some(first) = sub.first() {
                program_body_str(first)
            } else {
                "0".into()
            }
        }
        "break" | "continue" => k.name.clone(),
        "program" => emit_program(k).0,
        _ => expr_str(k),
    }
}

fn flatten_apply_args<'a>(args: &'a [&'a XmlElem]) -> Vec<&'a XmlElem> {
    let mut out = Vec::new();
    for &a in args {
        let a = unwrap_provenance(a);
        if a.name == "sequence" {
            for s in a.elems() {
                out.push(s);
            }
        } else {
            out.push(a);
        }
    }
    out
}

fn emit_apply(el: &XmlElem) -> (String, u8) {
    let kids: Vec<&XmlElem> = el.elems().collect();
    if kids.is_empty() {
        return ("0".into(), 7);
    }
    let op = unwrap_provenance(kids[0]);
    let raw_args = &kids[1..];
    let args = flatten_apply_args(raw_args);

    match op.name.as_str() {
        "matcol" | "matrow" if args.len() == 2 => {
            (format!("{}({}, {})", if op.name == "matcol" { "col" } else { "row" }, expr_str(args[0]), expr_str(args[1])), 7)
        }
        "plus" if args.len() >= 2 => {
            let mut acc = wrap_if(emit_expr(args[0]), 2);
            for a in &args[1..] {
                acc.push_str(" + ");
                acc.push_str(&wrap_if(emit_expr(a), 2));
            }
            (acc, 2)
        }
        "minus" if args.len() >= 2 => {
            let l = wrap_if(emit_expr(args[0]), 2);
            let r = wrap_if(emit_expr(args[1]), 3);
            (format!("{l} - {r}"), 2)
        }
        "mult" if args.len() >= 2 => {
            let mut acc = wrap_if(emit_expr(args[0]), 3);
            for a in &args[1..] {
                acc.push_str(" * ");
                acc.push_str(&wrap_if(emit_expr(a), 3));
            }
            (acc, 3)
        }
        "div" if args.len() >= 2 => {
            let l = wrap_if(emit_expr(args[0]), 3);
            let r = wrap_if(emit_expr(args[1]), 4);
            (format!("{l} / {r}"), 3)
        }
        "neg" if !args.is_empty() => {
            let inner = wrap_if(emit_expr(args[0]), 5);
            (format!("-{inner}"), 4)
        }
        "conjugate" if !args.is_empty() => (format!("conj({})", expr_str(args[0])), 7),
        "pow" if args.len() >= 2 => {
            let base = wrap_if(emit_expr(args[0]), 6);
            let exp = wrap_if(emit_expr(args[1]), 5);
            (format!("{base}^{exp}"), 5)
        }
        "sqrt" if !args.is_empty() => (format!("sqrt({})", expr_str(args[0])), 7),
        "nthRoot" if args.len() >= 2 => {
            (format!("nthroot({}, {})", expr_str(args[0]), expr_str(args[1])), 7)
        }
        "absval" | "determinant" if !args.is_empty() => {
            (format!("|{}|", expr_str(args[0])), 7)
        }
        "factorial" if !args.is_empty() => {
            let base = wrap_if(emit_expr(args[0]), 6);
            (format!("{base}!"), 6)
        }
        "indexer" if args.len() >= 2 => {
            let base = wrap_if(emit_expr(args[0]), 6);
            let idx: Vec<String> = args[1..].iter().map(|a| expr_str(a)).collect();
            (format!("{base}[{}]", idx.join(", ")), 6)
        }
        "transpose" if !args.is_empty() => {
            let base = wrap_if(emit_expr(args[0]), 6);
            (format!("{base}^T"), 5)
        }
        "cross" | "crossProduct" if args.len() >= 2 => {
            (format!("cross({}, {})", expr_str(args[0]), expr_str(args[1])), 7)
        }
        "vectorize" if !args.is_empty() => {
            fn elementwise(el: &mut XmlElem) {
                if el.name.rsplit(':').next()==Some("absval") {el.name="elementwise_abs".into();}
                for child in &mut el.children {if let XmlChild::Elem(e)=child {elementwise(e);}}
            }
            let mut inner=args[0].clone();elementwise(&mut inner);emit_expr(&inner)
        },
        "elementwise_abs" if !args.is_empty() => (format!("abs({})",expr_str(args[0])),7),
        "percent" if !args.is_empty() => {
            let inner = wrap_if(emit_expr(args[0]), 4);
            (format!("{inner} / 100"), 3)
        }
        "degree" if !args.is_empty() => {
            let inner = wrap_if(emit_expr(args[0]), 4);
            (format!("{inner} * deg"), 3)
        }
        "equal" if args.len() >= 2 => {
            (format!("{} == {}", wrap_if(emit_expr(args[0]), 2), wrap_if(emit_expr(args[1]), 2)), 1)
        }
        "notEqual" if args.len() >= 2 => {
            (format!("{} != {}", wrap_if(emit_expr(args[0]), 2), wrap_if(emit_expr(args[1]), 2)), 1)
        }
        "lessThan" | "greaterThan" | "lessOrEqual" | "greaterOrEqual" if args.len() >= 2 => {
            emit_chained_cmp(op.name.as_str(), args[0], args[1])
        }
        "and" if args.len() >= 2 => {
            let parts: Vec<String> = args.iter().map(|a| wrap_if(emit_expr(a), 1)).collect();
            (parts.join(" && "), 0)
        }
        "or" if args.len() >= 2 => {
            let parts: Vec<String> = args.iter().map(|a| wrap_if(emit_expr(a), 1)).collect();
            (parts.join(" || "), 0)
        }
        "xor" if args.len() >= 2 => {
            let parts: Vec<String> = args.iter().map(|a| wrap_if(emit_expr(a), 1)).collect();
            (parts.join(" ⊕ "), 0)
        }
        "not" if !args.is_empty() => (format!("!{}", wrap_if(emit_expr(args[0]), 5)), 4),
        "summation" => (emit_bigop("sum", raw_args), 7),
        "product" => (emit_bigop("prod", raw_args), 7),
        "integral" | "symbolicIntegral" => (emit_integral(raw_args, op.name == "symbolicIntegral"), 7),
        "derivative" | "symbolicDerivative" => (emit_derivative(raw_args, op.name == "symbolicDerivative"), 7),
        _ => {
            let callee = match op.name.as_str() {
                "id" => format_id(op),
                "Find" | "Minerr" | "odesolve" | "genfit" | "Maximize" | "Minimize" => op.name.clone(),
                "maximize" => "Maximize".into(),
                "minimize" => "Minimize".into(),
                "Polyroots" => "polyroots".into(),
                _ => wrap_if(emit_expr(op), 7),
            };
            let arg_strs: Vec<String> = args.iter().map(|a| expr_str(a)).collect();
            (format!("{callee}({})", arg_strs.join(", ")), 7)
        }
    }
}

fn cmp_sym(name: &str) -> Option<&'static str> {
    match name {
        "lessThan" => Some("<"),
        "greaterThan" => Some(">"),
        "lessOrEqual" => Some("<="),
        "greaterOrEqual" => Some(">="),
        _ => None,
    }
}

fn emit_chained_cmp_parts(op_name: &str, lhs: &XmlElem, rhs: &XmlElem) -> (String, String, bool) {
    let sym = cmp_sym(op_name).unwrap_or("<");
    let lhs = unwrap_provenance(lhs);
    if lhs.name == "apply" {
        let kids: Vec<&XmlElem> = lhs.elems().collect();
        if kids.len() >= 3 {
            let inner_op = unwrap_provenance(kids[0]);
            if cmp_sym(inner_op.name.as_str()).is_some() {
                let inner_args = flatten_apply_args(&kids[1..]);
                if inner_args.len() >= 2 {
                    let (left_chain, mid_str, _) =
                        emit_chained_cmp_parts(inner_op.name.as_str(), inner_args[0], inner_args[1]);
                    let right_str = wrap_if(emit_expr(rhs), 2);
                    return (
                        format!("{left_chain} && {mid_str} {sym} {right_str}"),
                        right_str,
                        true,
                    );
                }
            }
        }
    }
    let l_str = wrap_if(emit_expr(lhs), 2);
    let r_str = wrap_if(emit_expr(rhs), 2);
    (format!("{l_str} {sym} {r_str}"), r_str, false)
}

fn emit_chained_cmp(op_name: &str, lhs: &XmlElem, rhs: &XmlElem) -> (String, u8) {
    let (expr, _, chained) = emit_chained_cmp_parts(op_name, lhs, rhs);
    (expr, if chained { 0 } else { 1 })
}

fn extract_lambda(lam: &XmlElem) -> (Option<String>, String) {
    let mut bvar: Option<String> = None;
    let mut body: Option<String> = None;
    for k in lam.elems() {
        let k = unwrap_provenance(k);
        if k.name == "boundVars" {
            if let Some(v) = k.elems().next() {
                let v = unwrap_provenance(v);
                if v.name != "placeholder" {
                    bvar = Some(expr_str(v));
                }
            }
        } else {
            body = Some(expr_str(k));
        }
    }
    (bvar, body.unwrap_or_else(|| "0".into()))
}

fn extract_bounds(rest: &[&XmlElem]) -> Option<(String, String)> {
    let mut lo: Option<String> = None;
    let mut hi: Option<String> = None;
    for &k in rest {
        let k = unwrap_provenance(k);
        match k.name.as_str() {
            "range" | "bounds" => {
                let sub: Vec<&XmlElem> = k.elems().collect();
                if sub.len() >= 2 {
                    let s0 = unwrap_provenance(sub[0]);
                    let s1 = unwrap_provenance(sub[1]);
                    let l_node = if s0.name == "lowerBound" { s0.elems().next().unwrap_or(s0) } else { s0 };
                    let h_node = if s1.name == "upperBound" { s1.elems().next().unwrap_or(s1) } else { s1 };
                    if l_node.name != "placeholder" && h_node.name != "placeholder" {
                        return Some((expr_str(l_node), expr_str(h_node)));
                    }
                }
            }
            "lowerBound" => {
                if let Some(v) = k.elems().next() {
                    let v = unwrap_provenance(v);
                    if v.name != "placeholder" {
                        lo = Some(expr_str(v));
                    }
                }
            }
            "upperBound" => {
                if let Some(v) = k.elems().next() {
                    let v = unwrap_provenance(v);
                    if v.name != "placeholder" {
                        hi = Some(expr_str(v));
                    }
                }
            }
            _ => {
                if k.name != "placeholder" {
                    if lo.is_none() {
                        lo = Some(expr_str(k));
                    } else if hi.is_none() {
                        hi = Some(expr_str(k));
                    }
                }
            }
        }
    }
    match (lo, hi) {
        (Some(a), Some(b)) => Some((a, b)),
        _ => None,
    }
}

fn emit_bigop(fn_name: &str, args: &[&XmlElem]) -> String {
    if args.is_empty() {
        return format!("{fn_name}(0)");
    }
    let lam = unwrap_provenance(args[0]);
    let (bvar, body) = if lam.name == "lambda" {
        extract_lambda(lam)
    } else {
        (None, expr_str(lam))
    };
    match (bvar, extract_bounds(&args[1..])) {
        (None, _) => format!("{fn_name}({body})"),
        (Some(v), Some((lo, hi))) => format!("{fn_name}({body}, {v}, {lo}, {hi})"),
        (Some(v), None) => format!("{fn_name}({body}, {v})"),
    }
}

fn emit_integral(args: &[&XmlElem], symbolic: bool) -> String {
    if args.is_empty() {
        return "int(0, x, 0, 1)".into();
    }
    let lam = unwrap_provenance(args[0]);
    let (bvar, body) = if lam.name == "lambda" {
        extract_lambda(lam)
    } else {
        (None, expr_str(lam))
    };
    let var = bvar.unwrap_or_else(|| "x".into());
    if let Some((lo, hi)) = extract_bounds(&args[1..]) {
        format!("int({body}, {var}, {lo}, {hi})")
    } else if symbolic {
        format!("int({body}, {var})")
    } else {
        format!("int({body}, {var}, 0, 1)")
    }
}

fn emit_derivative(args: &[&XmlElem], symbolic: bool) -> String {
    for &a in args {
        let a = unwrap_provenance(a);
        if a.name == "lambda" {
            let (bvar, body) = extract_lambda(a);
            let var = bvar.unwrap_or_else(|| "x".into());
            if symbolic {
                let degree = args.iter().map(|e| unwrap_provenance(e)).find(|e| e.name == "degree")
                    .and_then(|e| e.elems().next()).map(unwrap_provenance).filter(|e| e.name != "placeholder");
                return if let Some(degree) = degree { format!("deriv({body}, {var}, {})", expr_str(degree)) }
                    else { format!("deriv({body}, {var})") };
            }
            return format!("deriv({body}, {var}, {var})");
        }
    }
    if let Some(&first) = args.first() {
        format!("deriv({}, x, x)", expr_str(first))
    } else {
        "deriv(0, x, x)".into()
    }
}

// ---------------------------------------------------------------------------
// Text region import
// ---------------------------------------------------------------------------

fn text_region_to_markdown(text_el: &XmlElem) -> String {
    let mut lines = Vec::new();
    let mut has_p = false;
    for child in &text_el.children {
        if let XmlChild::Elem(p) = child {
            if p.name == "p" {
                has_p = true;
                let mut line = String::new();
                collect_inline_text(p, &mut line);
                let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                let style = p.attr("style").unwrap_or("");
                let list_type = p.attr("list-style-type").unwrap_or("");
                let formatted = if !trimmed.trim().is_empty() {
                    let body = trimmed.trim_start_matches(&['\n', '\t'][..]);
                    if style.eq_ignore_ascii_case("Heading 1") && !body.starts_with('#') {
                        format!("# {body}")
                    } else if style.eq_ignore_ascii_case("Heading 2") && !body.starts_with('#') {
                        format!("## {body}")
                    } else if style.eq_ignore_ascii_case("Heading 3") && !body.starts_with('#') {
                        format!("### {body}")
                    } else if matches!(list_type, "disc" | "bullet" | "circle" | "square" | "decimal")
                        && !body.starts_with("- ")
                    {
                        format!("- {body}")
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
        }
    }
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    if has_p {
        lines.join("\n")
    } else {
        let mut s = String::new();
        collect_inline_text(text_el, &mut s);
        s.trim().to_string()
    }
}

fn collect_inline_text(el: &XmlElem, out: &mut String) {
    collect_inline_text_styled(el, out, false, false);
}

fn collect_inline_text_styled(el: &XmlElem, out: &mut String, in_bold: bool, in_italic: bool) {
    let preserve = el.attr("space") == Some("preserve");
    match el.name.as_str() {
        "br" => {
            out.push('\n');
            return;
        }
        "tab" => {
            out.push('\t');
            return;
        }
        "sp" => {
            let t = el.direct_text();
            if !t.is_empty() {
                out.push_str(&t);
            } else {
                let count = el.attr("count").and_then(|c| c.parse::<usize>().ok()).unwrap_or(1);
                for _ in 0..count.min(64) {
                    out.push(' ');
                }
            }
            return;
        }
        _ => {}
    }

    let add_bold = !in_bold
        && (el.name == "b"
            || el.name == "strong"
            || (el.name == "f"
                && el
                    .attr("weight")
                    .map(|v| v.trim().eq_ignore_ascii_case("bold"))
                    .unwrap_or(false)));
    let add_italic = !in_italic
        && (el.name == "i"
            || el.name == "em"
            || (el.name == "f"
                && el
                    .attr("style")
                    .map(|v| v.trim().eq_ignore_ascii_case("italic"))
                    .unwrap_or(false)));

    if add_bold || add_italic {
        let mut inner = String::new();
        collect_inline_children(el, &mut inner, preserve, in_bold || add_bold, in_italic || add_italic);
        let marker = match (add_bold, add_italic) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            (false, false) => "",
        };
        push_wrapped_inline(out, &inner, marker);
    } else {
        collect_inline_children(el, out, preserve, in_bold, in_italic);
    }
}

fn collect_inline_children(
    el: &XmlElem,
    out: &mut String,
    preserve: bool,
    in_bold: bool,
    in_italic: bool,
) {
    for child in &el.children {
        match child {
            XmlChild::Text(t) => {
                if !preserve
                    && el.name == "p"
                    && t.trim().is_empty()
                    && (t.contains('\n') || t.contains('\t'))
                {
                    // Pretty-print indentation between inline tags inside `<p>`.
                    continue;
                }
                out.push_str(t);
            }
            XmlChild::Elem(sub) => collect_inline_text_styled(sub, out, in_bold, in_italic),
        }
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
// Export (Sheet -> .xmcd)
// ---------------------------------------------------------------------------

/// Options controlling `.xmcd` export behavior.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExportOptions {
    /// Split `a[i] := expr =` (range-indexed define with inline `=`) into `a[i] := expr`
    /// plus a separate `a[i] =` region to the right so Mathcad 15 displays value tables
    /// instead of `= ...`.
    pub split_range_eval: bool,
}

/// Export a [`Sheet`] to Mathcad 15 (`.xmcd`) XML using default options.
pub fn export_xmcd(sheet: &Sheet) -> String {
    export_xmcd_with_options(sheet, ExportOptions::default())
}

/// Export a [`Sheet`] to Mathcad 15 (`.xmcd`) XML with explicit [`ExportOptions`].
pub fn export_xmcd_with_options(sheet: &Sheet, opts: ExportOptions) -> String {
    let mut origin = "0".to_string();
    let mut vec_vars: std::collections::HashSet<String> = std::collections::HashSet::new();
    for id in sheet.order() {
        if let Some(r) = sheet.get(id) {
            if r.kind == Kind::Math {
                match math::parse_stmt(&r.text) {
                    Ok(Stmt::Define { name, expr, .. }) => {
                        if name == "ORIGIN" {
                            if let Expr::Num(v) = expr {
                                origin = fmt_real(v);
                            }
                        }
                        let is_1d_mat = matches!(
                            &expr,
                            Expr::Matrix(rows)
                                if (rows.len() > 1 && rows.first().is_some_and(|r| r.len() == 1))
                                    || (rows.len() == 1 && rows[0].len() > 1)
                        );
                        if is_1d_mat || uses_unindexed_vec(&expr, &vec_vars) {
                            vec_vars.insert(name);
                        }
                    }
                    Ok(Stmt::IndexDefine { name, indices, .. }) if indices.len() == 1 => {
                        vec_vars.insert(name);
                    }
                    _ => {}
                }
            }
        }
    }

    let mut out = String::with_capacity(4096);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
    out.push_str(
        "<worksheet version=\"3.0.3\" xmlns=\"http://schemas.mathsoft.com/worksheet30\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:ws=\"http://schemas.mathsoft.com/worksheet30\" \
         xmlns:ml=\"http://schemas.mathsoft.com/math30\" \
         xmlns:u=\"http://schemas.mathsoft.com/units10\" \
         xmlns:p=\"http://schemas.mathsoft.com/provenance10\">\n",
    );
    out.push_str("\t<pointReleaseData />\n");
    out.push_str("\t<metadata>\n\t\t<generator>calcnote</generator>\n\t</metadata>\n");
    out.push_str("\t<settings>\n\t\t<presentation>\n");
    out.push_str("\t\t\t<textRendering>\n\t\t\t\t<textStyles>\n");
    out.push_str("\t\t\t\t\t<textStyle name=\"Normal\">\n");
    out.push_str("\t\t\t\t\t\t<blockAttr margin-left=\"0\" margin-right=\"0\" text-indent=\"inherit\" text-align=\"left\" list-style-type=\"inherit\" tabs=\"inherit\" />\n");
    out.push_str("\t\t\t\t\t\t<inlineAttr font-family=\"Arial\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" line-through=\"false\" vertical-align=\"baseline\" />\n");
    out.push_str("\t\t\t\t\t</textStyle>\n");
    out.push_str("\t\t\t\t\t<textStyle name=\"Heading 1\">\n");
    out.push_str("\t\t\t\t\t\t<blockAttr margin-left=\"0\" margin-right=\"0\" text-indent=\"inherit\" text-align=\"left\" list-style-type=\"inherit\" tabs=\"inherit\" />\n");
    out.push_str("\t\t\t\t\t\t<inlineAttr font-family=\"Arial\" font-charset=\"0\" font-size=\"14\" font-weight=\"bold\" font-style=\"normal\" underline=\"false\" line-through=\"false\" vertical-align=\"baseline\" />\n");
    out.push_str("\t\t\t\t\t</textStyle>\n");
    out.push_str("\t\t\t\t\t<textStyle name=\"Heading 2\">\n");
    out.push_str("\t\t\t\t\t\t<blockAttr margin-left=\"0\" margin-right=\"0\" text-indent=\"inherit\" text-align=\"left\" list-style-type=\"inherit\" tabs=\"inherit\" />\n");
    out.push_str("\t\t\t\t\t\t<inlineAttr font-family=\"Arial\" font-charset=\"0\" font-size=\"12\" font-weight=\"bold\" font-style=\"italic\" underline=\"false\" line-through=\"false\" vertical-align=\"baseline\" />\n");
    out.push_str("\t\t\t\t\t</textStyle>\n");
    out.push_str("\t\t\t\t\t<textStyle name=\"Heading 3\">\n");
    out.push_str("\t\t\t\t\t\t<blockAttr margin-left=\"0\" margin-right=\"0\" text-indent=\"inherit\" text-align=\"left\" list-style-type=\"inherit\" tabs=\"inherit\" />\n");
    out.push_str("\t\t\t\t\t\t<inlineAttr font-family=\"Arial\" font-charset=\"0\" font-size=\"12\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" line-through=\"false\" vertical-align=\"baseline\" />\n");
    out.push_str("\t\t\t\t\t</textStyle>\n");
    out.push_str("\t\t\t\t</textStyles>\n\t\t\t</textRendering>\n");
    out.push_str("\t\t\t<mathRendering equation-color=\"#000\">\n");
    out.push_str("\t\t\t\t<operators multiplication=\"narrow-dot\" derivative=\"derivative\" literal-subscript=\"large\" definition=\"colon-equal\" global-definition=\"triple-equal\" local-definition=\"left-arrow\" equality=\"bold-equal\" symbolic-evaluation=\"right-arrow\" />\n");
    out.push_str("\t\t\t\t<mathStyles>\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"Variables\" font-family=\"Times New Roman\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"Constants\" font-family=\"Times New Roman\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 1\" font-family=\"Arial\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 2\" font-family=\"Courier New\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 3\" font-family=\"Arial\" font-charset=\"0\" font-size=\"10\" font-weight=\"bold\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 4\" font-family=\"Times New Roman\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"italic\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 5\" font-family=\"Times New Roman\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 6\" font-family=\"Arial\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"User 7\" font-family=\"Times New Roman\" font-charset=\"0\" font-size=\"10\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t\t<mathStyle name=\"Math Text Font\" font-family=\"Times New Roman\" font-charset=\"0\" font-size=\"14\" font-weight=\"normal\" font-style=\"normal\" underline=\"false\" />\n");
    out.push_str("\t\t\t\t</mathStyles>\n");
    out.push_str("\t\t\t\t<dimensionNames mass=\"mass\" length=\"length\" time=\"time\" current=\"current\" thermodynamic-temperature=\"temperature\" luminous-intensity=\"luminosity\" amount-of-substance=\"substance\" display=\"false\" />\n");
    out.push_str("\t\t\t\t<symbolics derivation-steps-style=\"vertical-insert\" show-comments=\"false\" evaluate-in-place=\"false\" />\n");
    out.push_str("\t\t\t\t<results numeric-only=\"true\">\n");
    let _ = writeln!(
        out,
        "\t\t\t\t\t<general precision=\"{}\" show-trailing-zeros=\"false\" radix=\"dec\" complex-threshold=\"10\" zero-threshold=\"15\" imaginary-value=\"i\" exponential-threshold=\"3\" />",
        sheet.decimals.min(15)
    );
    out.push_str("\t\t\t\t\t<matrix display-style=\"auto\" expand-nested-arrays=\"false\" />\n");
    out.push_str("\t\t\t\t\t<unit format-units=\"true\" simplify-units=\"true\" fractional-unit-exponent=\"false\" />\n");
    out.push_str("\t\t\t\t</results>\n");
    out.push_str("\t\t\t</mathRendering>\n");
    out.push_str("\t\t\t<pageModel show-page-frame=\"false\" show-header-frame=\"false\" show-footer-frame=\"false\" header-footer-start-page=\"1\" paper-code=\"1\" orientation=\"portrait\" print-single-page-width=\"false\" page-width=\"612\" page-height=\"792\">\n");
    out.push_str("\t\t\t\t<margins left=\"72\" right=\"72\" top=\"72\" bottom=\"72\" />\n");
    out.push_str("\t\t\t\t<header use-full-page-width=\"false\" />\n");
    out.push_str("\t\t\t\t<footer use-full-page-width=\"false\" />\n");
    out.push_str("\t\t\t</pageModel>\n");
    out.push_str("\t\t\t<colorModel background-color=\"#fff\" default-highlight-color=\"#ffff80\" />\n");
    out.push_str("\t\t\t<language math=\"ru\" UI=\"ru\" />\n");
    out.push_str("\t\t</presentation>\n");
    out.push_str("\t\t<calculation>\n");
    let _ = writeln!(
        out,
        "\t\t\t<builtInVariables array-origin=\"{}\" convergence-tolerance=\"0.001\" constraint-tolerance=\"0.001\" random-seed=\"1\" prn-precision=\"4\" prn-col-width=\"8\" />",
        xml_escape(&origin)
    );
    out.push_str("\t\t\t<calculationBehavior automatic-recalculation=\"true\" matrix-strict-singularity-check=\"false\" optimize-expressions=\"false\" exact-boolean=\"true\" strings-use-origin=\"false\" zero-over-zero=\"error\">\n");
    out.push_str("\t\t\t\t<compatibility multiple-assignment=\"MC12\" local-assignment=\"MC12\" />\n");
    out.push_str("\t\t\t</calculationBehavior>\n");
    out.push_str("\t\t\t<units>\n\t\t\t\t<currentUnitSystem name=\"si\" customized=\"false\" />\n\t\t\t</units>\n");
    out.push_str("\t\t</calculation>\n");
    out.push_str("\t\t<editor view-annotations=\"false\" view-regions=\"false\">\n");
    out.push_str("\t\t\t<ruler is-visible=\"false\" ruler-unit=\"in\" />\n");
    out.push_str("\t\t\t<grid granularity-x=\"6\" granularity-y=\"6\" />\n");
    out.push_str("\t\t</editor>\n");
    out.push_str("\t\t<fileFormat image-type=\"none\" image-quality=\"75\" save-numeric-results=\"true\" exclude-large-results=\"false\" save-text-images=\"false\" screen-dpi=\"96\" />\n");
    out.push_str("\t\t<miscellaneous>\n");
    out.push_str("\t\t\t<handbook handbook-region-tag-ub=\"100\" can-delete-original-handbook-regions=\"true\" can-delete-user-regions=\"true\" can-print=\"true\" can-copy=\"true\" can-save=\"true\" file-permission-mask=\"4294967295\" />\n");
    out.push_str("\t\t</miscellaneous>\n\t</settings>\n");
    out.push_str("\t<regions>\n");

    let mut rid = 0usize;
    let mut binary_items: Vec<(usize, String, String)> = Vec::new();
    for id in sheet.order() {
        let Some(r) = sheet.get(id) else { continue };
        rid += 1;
        let left = r.x / SCALE;
        let top = r.y / SCALE;
        let align_y = top + 9.0;
        let (w, h) = match r.kind {
            Kind::Plot => {
                let spec = r.plot.clone().unwrap_or_default();
                (spec.w / SCALE, spec.h / SCALE)
            }
            Kind::Image => match &r.image {
                Some(img) => (img.w / SCALE, img.h / SCALE),
                None => (240.0f32, 180.0f32),
            },
            Kind::Text => {
                let w_pt = r
                    .width
                    .map(|px| px / SCALE)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(240.0);
                (w_pt, 18.0f32)
            }
            Kind::Math => (240.0f32, 18.0f32),
        };
        let _ = writeln!(
            out,
            "\t\t<region region-id=\"{rid}\" left=\"{}\" top=\"{}\" width=\"{}\" height=\"{}\" align-x=\"{}\" align-y=\"{}\" show-border=\"false\" show-highlight=\"false\" is-protected=\"true\" z-order=\"0\" background-color=\"inherit\" tag=\"\">",
            fmt_pt(left),
            fmt_pt(top),
            fmt_pt(w),
            fmt_pt(h),
            fmt_pt(left),
            fmt_pt(align_y),
        );
        let mut extra_eval: Option<(Stmt, Option<usize>, bool)> = None;
        match r.kind {
            Kind::Math => {
                let dc = r.disable_calc.unwrap_or(false);
                let _ = writeln!(out, "\t\t\t<math optimize=\"false\" disable-calc=\"{dc}\">");
                match math::parse_stmt(&r.text) {
                    Ok(Stmt::IndexDefine { name, indices, expr, show: true, unit })
                        if opts.split_range_eval
                            && !indices.iter().all(|ix| matches!(ix, Expr::Num(_))) =>
                    {
                        let def_only = Stmt::IndexDefine {
                            name: name.clone(),
                            indices: indices.clone(),
                            expr,
                            show: false,
                            unit: None,
                        };
                        emit_stmt(&mut out, &def_only, 4, &vec_vars);
                        let eval_stmt = Stmt::Eval {
                            expr: Expr::Index(Box::new(Expr::Var(name)), indices),
                            unit,
                        };
                        extra_eval = Some((eval_stmt, r.decimals, dc));
                    }
                    Ok(stmt) => emit_stmt(&mut out, &stmt, 4, &vec_vars),
                    Err(_) => {
                        let _ = writeln!(
                            out,
                            "\t\t\t\t<ml:str xml:space=\"preserve\">{}</ml:str>",
                            xml_escape(&r.text)
                        );
                    }
                }
                if extra_eval.is_none() {
                    if let Some(prec) = r.decimals {
                        out.push_str("\t\t\t\t<resultFormat numeric-only=\"true\">\n");
                        let _ = writeln!(out, "\t\t\t\t\t<general precision=\"{}\" />", prec.min(15));
                        out.push_str("\t\t\t\t</resultFormat>\n");
                    }
                }
                out.push_str("\t\t\t</math>\n");
            }
            Kind::Text => {
                out.push_str("\t\t\t<text use-page-width=\"false\" push-down=\"false\" lock-width=\"false\">");
                emit_text_paragraphs(&mut out, &r.text);
                out.push_str("</text>\n");
            }
            Kind::Plot => {
                if let Some(spec) = r.plot.as_ref().filter(|p| p.is_3d) {
                    out.push_str(
                        "\t\t\t<component hide-arguments=\"false\" clsid-buddy=\"013500E0-1122-11DB-9380-000D56C6051A\" disable-calc=\"false\">\n",
                    );
                    out.push_str("\t\t\t\t<inputs>\n");
                    let ys = spec.ys.trim();
                    if !ys.is_empty() {
                        match math::parse_expr(ys) {
                            Ok(expr) => emit_expr_xml(&mut out, &expr, 5),
                            Err(_) => emit_id_xml(&mut out, ys, 5),
                        }
                    }
                    out.push_str("\t\t\t\t</inputs>\n");
                    out.push_str("\t\t\t\t<outputs />\n");
                    out.push_str("\t\t\t</component>\n");
                    if let Some(png_b64) = &spec.preview_png_b64 {
                        let item_id = binary_items.len() + 1;
                        binary_items.push((item_id, "none".into(), png_b64.clone()));
                        let _ = writeln!(out, "\t\t\t<rendering item-idref=\"{item_id}\" />");
                    }
                } else if let Some(spec) = &r.plot {
                    if let Some(raw_b64) = &spec.xmcd_item_b64 {
                        let item_id = binary_items.len() + 1;
                        let enc = spec.xmcd_item_encoding.clone().unwrap_or_else(|| "gzip".into());
                        binary_items.push((item_id, enc, raw_b64.clone()));
                        let _ = writeln!(out, "\t\t\t<plot disable-calc=\"false\" item-idref=\"{item_id}\" />");
                        if let Some(png_b64) = &spec.preview_png_b64 {
                            let ren_id = binary_items.len() + 1;
                            binary_items.push((ren_id, "none".into(), png_b64.clone()));
                            let _ = writeln!(out, "\t\t\t<rendering item-idref=\"{ren_id}\" />");
                        }
                    } else if let Some(png_b64) = &spec.preview_png_b64 {
                        let item_id = binary_items.len() + 1;
                        binary_items.push((item_id, "none".into(), png_b64.clone()));
                        out.push_str("\t\t\t<picture>\n");
                        let _ = writeln!(
                            out,
                            "\t\t\t\t<png item-idref=\"{item_id}\" display-width=\"{}\" display-height=\"{}\" />",
                            fmt_pt(spec.w / SCALE),
                            fmt_pt(spec.h / SCALE),
                        );
                        out.push_str("\t\t\t</picture>\n");
                    } else {
                        // Mathcad 15 cannot read a `<plot>` region without a binary `item-idref` blob;
                        // emit a readable text placeholder with the plot specification instead.
                        let label = format!(
                            "2D Plot: {} vs {} [{} .. {}]",
                            spec.ys.trim(),
                            spec.x.trim(),
                            spec.xmin.trim(),
                            spec.xmax.trim(),
                        );
                        out.push_str("\t\t\t<text use-page-width=\"false\" push-down=\"false\" lock-width=\"false\">");
                        emit_text_paragraphs(&mut out, &label);
                        out.push_str("</text>\n");
                    }
                } else {
                    out.push_str("\t\t\t<text use-page-width=\"false\" push-down=\"false\" lock-width=\"false\">");
                    emit_text_paragraphs(&mut out, "2D Plot");
                    out.push_str("</text>\n");
                }
            }
            Kind::Image => {
                if let Some(img) = &r.image {
                    let item_id = binary_items.len() + 1;
                    binary_items.push((item_id, "none".into(), img.png_b64.clone()));
                    out.push_str("\t\t\t<picture>\n");
                    let _ = writeln!(
                        out,
                        "\t\t\t\t<png item-idref=\"{item_id}\" display-width=\"{}\" display-height=\"{}\" />",
                        fmt_pt(img.w / SCALE),
                        fmt_pt(img.h / SCALE),
                    );
                    out.push_str("\t\t\t</picture>\n");
                } else {
                    out.push_str("\t\t\t<picture />\n");
                }
            }
        }
        out.push_str("\t\t</region>\n");
        if let Some((eval_stmt, dec, dc)) = extra_eval {
            rid += 1;
            let eval_left = left + 250.0;
            let _ = writeln!(
                out,
                "\t\t<region region-id=\"{rid}\" left=\"{}\" top=\"{}\" width=\"120\" height=\"18\" align-x=\"{}\" align-y=\"{}\" show-border=\"false\" show-highlight=\"false\" is-protected=\"true\" z-order=\"0\" background-color=\"inherit\" tag=\"\">",
                fmt_pt(eval_left),
                fmt_pt(top),
                fmt_pt(eval_left),
                fmt_pt(align_y),
            );
            let _ = writeln!(out, "\t\t\t<math optimize=\"false\" disable-calc=\"{dc}\">");
            emit_stmt(&mut out, &eval_stmt, 4, &vec_vars);
            if let Some(prec) = dec {
                out.push_str("\t\t\t\t<resultFormat numeric-only=\"true\">\n");
                let _ = writeln!(out, "\t\t\t\t\t<general precision=\"{}\" />", prec.min(15));
                out.push_str("\t\t\t\t</resultFormat>\n");
            }
            out.push_str("\t\t\t</math>\n");
            out.push_str("\t\t</region>\n");
        }
    }

    out.push_str("\t</regions>\n");
    if !binary_items.is_empty() {
        out.push_str("\t<binaryContent>\n");
        for (item_id, enc, b64) in binary_items {
            let _ = writeln!(
                out,
                "\t\t<item item-id=\"{item_id}\" content-encoding=\"{}\">{}</item>",
                xml_escape(&enc),
                xml_escape(&b64)
            );
        }
        out.push_str("\t</binaryContent>\n");
    }
    out.push_str("</worksheet>\n");
    out
}

fn emit_text_paragraphs(out: &mut String, text: &str) {
    for line in text.split('\n') {
        let (style, list_attr, body) = if let Some(rest) = line.strip_prefix("### ") {
            ("Heading 3", "inherit", rest)
        } else if let Some(rest) = line.strip_prefix("## ") {
            ("Heading 2", "inherit", rest)
        } else if let Some(rest) = line.strip_prefix("# ") {
            ("Heading 1", "inherit", rest)
        } else if let Some(rest) = line.strip_prefix("- ") {
            ("Normal", "disc", rest)
        } else {
            ("Normal", "inherit", line)
        };
        let _ = write!(
            out,
            "<p style=\"{style}\" margin-left=\"inherit\" margin-right=\"inherit\" text-indent=\"inherit\" list-style-type=\"{list_attr}\" tabs=\"inherit\" text-align=\"inherit\"><f family=\"Arial\" charset=\"0\" size=\"10\">"
        );
        emit_inline_markdown_xml(out, body);
        out.push_str("</f></p>");
    }
}

fn emit_inline_markdown_xml(out: &mut String, s: &str) {
    let mut i = 0usize;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with("***") {
            if let Some(end) = find_closing_delim(&rest[3..], "***") {
                let inner = &rest[3..3 + end];
                out.push_str("<b><i>");
                emit_inline_markdown_xml(out, inner);
                out.push_str("</i></b>");
                i += 3 + end + 3;
                continue;
            }
        }
        if rest.starts_with("**") {
            if let Some(end) = find_closing_delim(&rest[2..], "**") {
                let inner = &rest[2..2 + end];
                out.push_str("<b>");
                emit_inline_markdown_xml(out, inner);
                out.push_str("</b>");
                i += 2 + end + 2;
                continue;
            }
        }
        if rest.starts_with('*') && !rest.starts_with("**") {
            if let Some(end) = find_closing_delim(&rest[1..], "*") {
                let inner = &rest[1..1 + end];
                out.push_str("<i>");
                emit_inline_markdown_xml(out, inner);
                out.push_str("</i>");
                i += 1 + end + 1;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
        i += ch.len_utf8();
    }
}

fn find_closing_delim(after: &str, delim: &str) -> Option<usize> {
    let mut start = 0usize;
    while let Some(rel) = after[start..].find(delim) {
        let idx = start + rel;
        let inner = &after[..idx];
        if !inner.is_empty()
            && !inner.starts_with(char::is_whitespace)
            && !inner.ends_with(char::is_whitespace)
        {
            return Some(idx);
        }
        start = idx + delim.len();
    }
    None
}

fn uses_unindexed_vec(expr: &Expr, vec_vars: &std::collections::HashSet<String>) -> bool {
    match expr {
        Expr::Var(n) => vec_vars.contains(n),
        Expr::Index(_, _) => false,
        Expr::Neg(x) | Expr::Paren(x) | Expr::Fact(x) => uses_unindexed_vec(x, vec_vars),
        Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Pow(a, b) | Expr::Cmp(_, a, b) => {
            uses_unindexed_vec(a, vec_vars) || uses_unindexed_vec(b, vec_vars)
        }
        Expr::Call(name, args) => {
            if matches!(
                name.as_str(),
                "length" | "rows" | "cols" | "last" | "max" | "min" | "mean" | "sum"
                    | "submatrix" | "rkfixed" | "Rkadapt" | "lsolve" | "eigenvals"
                    | "eigenvecs" | "norm" | "cross" | "stack" | "augment" | "sort" | "reverse"
            ) {
                false
            } else {
                args.iter().any(|a| uses_unindexed_vec(a, vec_vars))
            }
        }
        _ => false,
    }
}

fn needs_vectorize(expr: &Expr, vec_vars: &std::collections::HashSet<String>) -> bool {
    match expr {
        Expr::Program(_) => false,
        Expr::Bin('/', a, b) => {
            uses_unindexed_vec(b, vec_vars)
                || needs_vectorize(a, vec_vars)
                || needs_vectorize(b, vec_vars)
        }
        Expr::Pow(a, b) => {
            let is_transpose = matches!(b.as_ref(), Expr::Var(t) if t == "T");
            (!is_transpose
                && (uses_unindexed_vec(a, vec_vars) || uses_unindexed_vec(b, vec_vars)))
                || needs_vectorize(a, vec_vars)
                || needs_vectorize(b, vec_vars)
        }
        Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Cmp(_, a, b) => {
            needs_vectorize(a, vec_vars) || needs_vectorize(b, vec_vars)
        }
        Expr::Neg(x) | Expr::Paren(x) | Expr::Fact(x) | Expr::Abs(x) => {
            needs_vectorize(x, vec_vars)
        }
        Expr::Call(name, args) => {
            let scalar_fn = matches!(
                name.as_str(),
                "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh"
                    | "sqrt" | "exp" | "ln" | "log" | "floor" | "ceil" | "round"
            );
            (scalar_fn && args.iter().any(|a| uses_unindexed_vec(a, vec_vars)))
                || args.iter().any(|a| needs_vectorize(a, vec_vars))
        }
        _ => false,
    }
}

fn emit_expr_maybe_vec(
    out: &mut String,
    expr: &Expr,
    indent: usize,
    vec_vars: &std::collections::HashSet<String>,
) {
    if needs_vectorize(expr, vec_vars) {
        let pad = "\t".repeat(indent);
        let _ = writeln!(out, "{pad}<ml:apply>");
        let _ = writeln!(out, "{pad}\t<ml:vectorize />");
        emit_expr_xml(out, expr, indent + 1);
        let _ = writeln!(out, "{pad}</ml:apply>");
    } else {
        emit_expr_xml(out, expr, indent);
    }
}

#[allow(unreachable_patterns)]
fn emit_stmt(
    out: &mut String,
    stmt: &Stmt,
    indent: usize,
    vec_vars: &std::collections::HashSet<String>,
) {
    let pad = "\t".repeat(indent);
    match stmt {
        Stmt::MultiDefine { names, expr, show, .. } => {
            let target = Expr::Matrix(vec![names.iter().map(|n| Expr::Var(n.clone())).collect()]);
            let _ = writeln!(out, "{}<ml:define>", " ".repeat(indent));
            emit_expr_xml(out, &target, indent + 2);
            emit_expr_xml(out, expr, indent + 2);
            let _ = writeln!(out, "{}</ml:define>", " ".repeat(indent));
            let _ = show;
        }
        Stmt::Define { name, expr, show, .. } => {
            let _ = writeln!(out, "{pad}<ml:define>");
            emit_id_xml(out, name, indent + 1);
            if *show {
                let _ = writeln!(out, "{pad}\t<ml:eval placeholderMultiplicationStyle=\"default\">");
                emit_expr_maybe_vec(out, expr, indent + 2, vec_vars);
                let _ = writeln!(out, "{pad}\t\t<ml:unitOverride><ml:placeholder /></ml:unitOverride>");
                let _ = writeln!(out, "{pad}\t</ml:eval>");
            } else {
                emit_expr_maybe_vec(out, expr, indent + 1, vec_vars);
            }
            let _ = writeln!(out, "{pad}</ml:define>");
        }
        Stmt::IndexDefine { name, indices, expr, show, .. } => {
            let _ = writeln!(out, "{pad}<ml:define>");
            let _ = writeln!(out, "{pad}\t<ml:apply>");
            let column_index = match indices.as_slice() {
                [Expr::Call(tag, args)] if tag == "__column_target" => Some(&args[0]),
                _ => None,
            };
            let _ = writeln!(out, "{pad}\t\t<ml:{} />", if column_index.is_some() { "matcol" } else { "indexer" });
            emit_id_xml(out, name, indent + 2);
            if let Some(index) = column_index {
                emit_expr_xml(out, index, indent + 2);
            } else if indices.len() == 1 {
                emit_expr_xml(out, &indices[0], indent + 2);
            } else {
                let _ = writeln!(out, "{pad}\t\t<ml:sequence>");
                for ix in indices {
                    emit_expr_xml(out, ix, indent + 3);
                }
                let _ = writeln!(out, "{pad}\t\t</ml:sequence>");
            }
            let _ = writeln!(out, "{pad}\t</ml:apply>");
            if *show {
                let _ = writeln!(out, "{pad}\t<ml:eval placeholderMultiplicationStyle=\"default\">");
                emit_expr_xml(out, expr, indent + 2);
                let _ = writeln!(out, "{pad}\t\t<ml:unitOverride><ml:placeholder /></ml:unitOverride>");
                let _ = writeln!(out, "{pad}\t</ml:eval>");
            } else {
                emit_expr_xml(out, expr, indent + 1);
            }
            let _ = writeln!(out, "{pad}</ml:define>");
        }
        Stmt::Func { name, params, expr, .. } => {
            let _ = writeln!(out, "{pad}<ml:define>");
            let _ = writeln!(out, "{pad}\t<ml:function>");
            emit_id_xml(out, name, indent + 2);
            let _ = writeln!(out, "{pad}\t\t<ml:boundVars>");
            for p in params {
                emit_id_xml(out, p, indent + 3);
            }
            let _ = writeln!(out, "{pad}\t\t</ml:boundVars>");
            let _ = writeln!(out, "{pad}\t</ml:function>");
            emit_expr_xml(out, expr, indent + 1);
            let _ = writeln!(out, "{pad}</ml:define>");
        }
        Stmt::Eval { expr, unit, .. } => {
            let _ = writeln!(out, "{pad}<ml:eval placeholderMultiplicationStyle=\"default\">");
            emit_expr_maybe_vec(out, expr, indent + 1, vec_vars);
            if let Some(u) = unit {
                let _ = writeln!(out, "{pad}\t<ml:unitOverride>");
                emit_expr_xml(out, u, indent + 2);
                let _ = writeln!(out, "{pad}\t</ml:unitOverride>");
            } else {
                let _ = writeln!(out, "{pad}\t<ml:unitOverride><ml:placeholder /></ml:unitOverride>");
            }
            let _ = writeln!(out, "{pad}</ml:eval>");
        }
        Stmt::Bare(expr) => emit_expr_maybe_vec(out, expr, indent, vec_vars),
        Stmt::SymEval { expr, modifiers } => emit_symbolic_xml(
            out, &crate::symbolic::prepare_xml_expression(expr.clone()), modifiers, indent),
    }
}

fn emit_symbolic_xml(out: &mut String, expr: &Expr, modifiers: &[math::SymMod], indent: usize) {
    let pad = "\t".repeat(indent);
    let _ = writeln!(out, "{pad}<ml:symEval style=\"default\" hide-keywords=\"false\" hide-lhs=\"false\">");
    let modifier = if let Some((last, rest)) = modifiers.split_last() {
        if rest.is_empty() { emit_expr_xml(out, expr, indent + 1); }
        else { emit_symbolic_xml(out, expr, rest, indent + 1); }
        Some(last)
    } else {
        emit_expr_xml(out, expr, indent + 1);
        None
    };
    if let Some(modifier) = modifier {
        let _ = writeln!(out, "{pad}\t<ml:command>");
        fn emit_command(out: &mut String, name: &str, args: &[Expr], indent: usize) {
            let pad = "\t".repeat(indent);
            if let Some((last, previous)) = args.split_last() {
                let _ = writeln!(out, "{pad}<ml:sequence>");
                emit_command(out, name, previous, indent + 1);
                emit_expr_xml(out, last, indent + 1);
                let _ = writeln!(out, "{pad}</ml:sequence>");
            } else {
                let _ = writeln!(out, "{pad}<ml:id xml:space=\"preserve\">{}</ml:id>", xml_escape(name));
            }
        }
        emit_command(out, &modifier.keyword, &modifier.args, indent + 2);
        let _ = writeln!(out, "{pad}\t</ml:command>");
    }
    let _ = writeln!(out, "{pad}</ml:symEval>");
}

fn split_ident_subscript(name: &str) -> (&str, Option<&str>) {
    let dot_idx = name.find('.');
    let under_idx = name.find('_');
    let split = match (dot_idx, under_idx) {
        (Some(d), Some(u)) => {
            if d < u {
                name.split_once('.')
            } else {
                name.split_once('_')
            }
        }
        (Some(_), None) => name.split_once('.'),
        (None, Some(_)) => name.split_once('_'),
        (None, None) => None,
    };
    if let Some((base, sub)) = split {
        if !base.is_empty() && !sub.is_empty() {
            return (base, Some(sub));
        }
    }
    (name, None)
}

fn emit_id_xml(out: &mut String, name: &str, indent: usize) {
    let pad = "\t".repeat(indent);
    let (base, sub) = split_ident_subscript(name);
    if let Some(s) = sub {
        let _ = writeln!(
            out,
            "{pad}<ml:id xml:space=\"preserve\" subscript=\"{}\">{}</ml:id>",
            xml_escape(s),
            xml_escape(base)
        );
    } else {
        let _ = writeln!(
            out,
            "{pad}<ml:id xml:space=\"preserve\">{}</ml:id>",
            xml_escape(base)
        );
    }
}

#[allow(unreachable_patterns)]
fn emit_expr_xml(out: &mut String, expr: &Expr, indent: usize) {
    let pad = "\t".repeat(indent);
    match expr {
        Expr::Num(v) => {
            if *v < 0.0 {
                let _ = writeln!(out, "{pad}<ml:apply>");
                let _ = writeln!(out, "{pad}\t<ml:neg />");
                let _ = writeln!(out, "{pad}\t<ml:real>{}</ml:real>", fmt_real(-*v));
                let _ = writeln!(out, "{pad}</ml:apply>");
            } else {
                let _ = writeln!(out, "{pad}<ml:real>{}</ml:real>", fmt_real(*v));
            }
        }
        Expr::Imag(v) => {
            let _ = writeln!(out, "{pad}<ml:imag>{v}i</ml:imag>");
        }
        Expr::Str(s) => {
            let _ = writeln!(out, "{pad}<ml:str xml:space=\"preserve\">{}</ml:str>", xml_escape(s));
        }
        Expr::Var(n) => emit_id_xml(out, n, indent),
        Expr::Neg(x) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:neg />");
            emit_expr_xml(out, x, indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::Bin(op, a, b) => {
            let tag = match op {
                '+' => "plus",
                '-' => "minus",
                '*' => "mult",
                '/' => "div",
                _ => "mult",
            };
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:{tag} />");
            emit_expr_xml(out, a, indent + 1);
            emit_expr_xml(out, b, indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::ImplMul(a, b) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:mult />");
            emit_expr_xml(out, a, indent + 1);
            emit_expr_xml(out, b, indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::Pow(a, b) => {
            if matches!(b.as_ref(), Expr::Var(t) if t == "T") {
                let _ = writeln!(out, "{pad}<ml:apply>");
                let _ = writeln!(out, "{pad}\t<ml:transpose />");
                emit_expr_xml(out, a, indent + 1);
                let _ = writeln!(out, "{pad}</ml:apply>");
            } else {
                let _ = writeln!(out, "{pad}<ml:apply>");
                let _ = writeln!(out, "{pad}\t<ml:pow />");
                emit_expr_xml(out, a, indent + 1);
                emit_expr_xml(out, b, indent + 1);
                let _ = writeln!(out, "{pad}</ml:apply>");
            }
        }
        Expr::Cmp(op, a, b) => {
            let tag = match *op {
                "==" => "equal",
                "!=" => "notEqual",
                "<" => "lessThan",
                ">" => "greaterThan",
                "<=" => "lessOrEqual",
                ">=" => "greaterOrEqual",
                "⊕" => "xor",
                "∧" => "and",
                "∨" => "or",
                _ => "equal",
            };
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:{tag} />");
            emit_expr_xml(out, a, indent + 1);
            emit_expr_xml(out, b, indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::Fact(x) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:factorial />");
            emit_expr_xml(out, x, indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::Paren(x) => {
            let _ = writeln!(out, "{pad}<ml:parens>");
            emit_expr_xml(out, x, indent + 1);
            let _ = writeln!(out, "{pad}</ml:parens>");
        }
        Expr::Abs(x) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:absval />");
            emit_expr_xml(out, x, indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::Matrix(rows) => {
            let r_cnt = rows.len();
            let c_cnt = rows.first().map(|r| r.len()).unwrap_or(0);
            let _ = writeln!(out, "{pad}<ml:matrix rows=\"{r_cnt}\" cols=\"{c_cnt}\">");
            // Mathcad `.xmcd` stores matrices in column-major order.
            for c in 0..c_cnt {
                for r in 0..r_cnt {
                    emit_expr_xml(out, &rows[r][c], indent + 1);
                }
            }
            let _ = writeln!(out, "{pad}</ml:matrix>");
        }
        Expr::Range(a, step, b) => {
            let _ = writeln!(out, "{pad}<ml:range>");
            if let Some(s) = step {
                let _ = writeln!(out, "{pad}\t<ml:sequence>");
                emit_expr_xml(out, a, indent + 2);
                emit_expr_xml(out, s, indent + 2);
                let _ = writeln!(out, "{pad}\t</ml:sequence>");
            } else {
                emit_expr_xml(out, a, indent + 1);
            }
            emit_expr_xml(out, b, indent + 1);
            let _ = writeln!(out, "{pad}</ml:range>");
        }
        Expr::Index(base, idx) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:indexer />");
            emit_expr_xml(out, base, indent + 1);
            if idx.len() == 1 {
                emit_expr_xml(out, &idx[0], indent + 1);
            } else {
                let _ = writeln!(out, "{pad}\t<ml:sequence>");
                for i in idx {
                    emit_expr_xml(out, i, indent + 2);
                }
                let _ = writeln!(out, "{pad}\t</ml:sequence>");
            }
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        Expr::Call(name, args) => emit_call_xml(out, name, args, indent),
        Expr::Program(stmts) => emit_program_xml(out, stmts, indent),
        _ => {
            let _ = writeln!(out, "{pad}<ml:placeholder />");
        }
    }
}

fn emit_program_xml(out: &mut String, stmts: &[ProgStmt], indent: usize) {
    let pad = "\t".repeat(indent);
    let _ = writeln!(out, "{pad}<ml:program>");
    for s in stmts {
        emit_prog_stmt_xml(out, s, indent + 1);
    }
    let _ = writeln!(out, "{pad}</ml:program>");
}

fn emit_prog_stmt_xml(out: &mut String, stmt: &ProgStmt, indent: usize) {
    let pad = "\t".repeat(indent);
    match stmt {
        ProgStmt::LocalDestructure(names, expr) => {
            let _ = writeln!(out, "{pad}<ml:localDefine><ml:matrix rows=\"{}\" cols=\"1\">", names.len());
            for name in names { let _ = writeln!(out, "{pad}<ml:id>{}</ml:id>", xml_escape(name)); }
            let _ = writeln!(out, "{pad}</ml:matrix>");
            emit_expr_xml(out, expr, indent + 1);
            let _ = writeln!(out, "{pad}</ml:localDefine>");
        }
        ProgStmt::LocalDef(name, expr) => {
            let _ = writeln!(out, "{pad}<ml:localDefine>");
            emit_id_xml(out, name, indent + 1);
            emit_expr_xml(out, expr, indent + 1);
            let _ = writeln!(out, "{pad}</ml:localDefine>");
        }
        ProgStmt::LocalIndexDef(name, indices, expr) => {
            let _ = writeln!(out, "{pad}<ml:localDefine>");
            let _ = writeln!(out, "{pad}\t<ml:apply>");
            let column_index = match indices.as_slice() {
                [Expr::Call(tag, args)] if tag == "__column_target" => Some(&args[0]),
                _ => None,
            };
            let _ = writeln!(out, "{pad}\t\t<ml:{} />", if column_index.is_some() { "matcol" } else { "indexer" });
            emit_id_xml(out, name, indent + 2);
            if let Some(index) = column_index {
                emit_expr_xml(out, index, indent + 2);
            } else if indices.len() == 1 {
                emit_expr_xml(out, &indices[0], indent + 2);
            } else {
                let _ = writeln!(out, "{pad}\t\t<ml:sequence>");
                for idx in indices {
                    emit_expr_xml(out, idx, indent + 3);
                }
                let _ = writeln!(out, "{pad}\t\t</ml:sequence>");
            }
            let _ = writeln!(out, "{pad}\t</ml:apply>");
            emit_expr_xml(out, expr, indent + 1);
            let _ = writeln!(out, "{pad}</ml:localDefine>");
        }
        ProgStmt::If(cond, body) => {
            let _ = writeln!(out, "{pad}<ml:ifThen>");
            emit_expr_xml(out, cond, indent + 1);
            emit_prog_stmt_xml(out, body, indent + 1);
            let _ = writeln!(out, "{pad}</ml:ifThen>");
        }
        ProgStmt::Otherwise(body) => {
            let _ = writeln!(out, "{pad}<ml:otherwise>");
            emit_prog_stmt_xml(out, body, indent + 1);
            let _ = writeln!(out, "{pad}</ml:otherwise>");
        }
        ProgStmt::For(var, iter, body) => {
            let _ = writeln!(out, "{pad}<ml:for>");
            emit_id_xml(out, var, indent + 1);
            emit_expr_xml(out, iter, indent + 1);
            emit_prog_stmt_xml(out, body, indent + 1);
            let _ = writeln!(out, "{pad}</ml:for>");
        }
        ProgStmt::While(cond, body) => {
            let _ = writeln!(out, "{pad}<ml:while>");
            emit_expr_xml(out, cond, indent + 1);
            emit_prog_stmt_xml(out, body, indent + 1);
            let _ = writeln!(out, "{pad}</ml:while>");
        }
        ProgStmt::Return(expr) => {
            let _ = writeln!(out, "{pad}<ml:return>");
            emit_expr_xml(out, expr, indent + 1);
            let _ = writeln!(out, "{pad}</ml:return>");
        }
        ProgStmt::Break => { let _ = writeln!(out, "{pad}<ml:break />"); }
        ProgStmt::Continue => { let _ = writeln!(out, "{pad}<ml:continue />"); }
        ProgStmt::OnError(body, fallback) => {
            let _ = writeln!(out, "{pad}<ml:tryCatch>");
            emit_prog_stmt_xml(out, body, indent + 1);
            emit_prog_stmt_xml(out, fallback, indent + 1);
            let _ = writeln!(out, "{pad}</ml:tryCatch>");
        }
        ProgStmt::Expr(expr) => emit_expr_xml(out, expr, indent),
    }
}

fn emit_call_xml(out: &mut String, name: &str, args: &[Expr], indent: usize) {
    if matches!(name, "col" | "row") && args.len() == 2 {
        let pad = "\t".repeat(indent);
        let _ = writeln!(out, "{pad}<ml:apply><ml:{} />", if name == "col" { "matcol" } else { "matrow" });
        for arg in args { emit_expr_xml(out, arg, indent + 1); }
        let _ = writeln!(out, "{pad}</ml:apply>");
        return;
    }

    let pad = "\t".repeat(indent);
    match name {
        "sqrt" if args.len() == 1 => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:sqrt />");
            emit_expr_xml(out, &args[0], indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "nthroot" if args.len() == 2 => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:nthRoot />");
            emit_expr_xml(out, &args[0], indent + 1);
            emit_expr_xml(out, &args[1], indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "sum" | "Σ" | "prod" | "Π" if matches!(args.len(), 1 | 2 | 4) => {
            let tag = if matches!(name, "sum" | "Σ") { "summation" } else { "product" };
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:{tag} />");
            let _ = writeln!(out, "{pad}\t<ml:lambda>");
            let _ = writeln!(out, "{pad}\t\t<ml:boundVars>");
            if args.len() >= 2 {
                emit_expr_xml(out, &args[1], indent + 3);
            } else {
                let _ = writeln!(out, "{pad}\t\t\t<ml:placeholder />");
            }
            let _ = writeln!(out, "{pad}\t\t</ml:boundVars>");
            emit_expr_xml(out, &args[0], indent + 2);
            let _ = writeln!(out, "{pad}\t</ml:lambda>");
            if args.len() == 4 {
                let _ = writeln!(out, "{pad}\t<ml:range>");
                emit_expr_xml(out, &args[2], indent + 2);
                emit_expr_xml(out, &args[3], indent + 2);
                let _ = writeln!(out, "{pad}\t</ml:range>");
            } else {
                let _ = writeln!(out, "{pad}\t<ml:bounds>");
                let _ = writeln!(out, "{pad}\t\t<ml:placeholder />");
                let _ = writeln!(out, "{pad}\t\t<ml:placeholder />");
                let _ = writeln!(out, "{pad}\t</ml:bounds>");
            }
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "int" | "∫" if matches!(args.len(), 2 | 4) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:integral />");
            let _ = writeln!(out, "{pad}\t<ml:lambda>");
            let _ = writeln!(out, "{pad}\t\t<ml:boundVars>");
            emit_expr_xml(out, &args[1], indent + 3);
            let _ = writeln!(out, "{pad}\t\t</ml:boundVars>");
            emit_expr_xml(out, &args[0], indent + 2);
            let _ = writeln!(out, "{pad}\t</ml:lambda>");
            let _ = writeln!(out, "{pad}\t<ml:bounds>");
            if args.len() == 4 {
                emit_expr_xml(out, &args[2], indent + 2);
                emit_expr_xml(out, &args[3], indent + 2);
            } else {
                let _ = writeln!(out, "{pad}\t\t<ml:placeholder />");
                let _ = writeln!(out, "{pad}\t\t<ml:placeholder />");
            }
            let _ = writeln!(out, "{pad}\t</ml:bounds>");
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "\0symbolic_derivative" | "deriv" if name == "\0symbolic_derivative"
            || matches!(args, [_, Expr::Var(var), Expr::Var(at)] if var == at) => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:derivative />");
            let _ = writeln!(out, "{pad}\t<ml:lambda>");
            let _ = writeln!(out, "{pad}\t\t<ml:boundVars>");
            emit_expr_xml(out, &args[1], indent + 3);
            let _ = writeln!(out, "{pad}\t\t</ml:boundVars>");
            emit_expr_xml(out, &args[0], indent + 2);
            let _ = writeln!(out, "{pad}\t</ml:lambda>");
            if name == "\0symbolic_derivative" && let Some(degree) = args.get(2) {
                let _ = writeln!(out, "{pad}\t<ml:degree>");
                emit_expr_xml(out, degree, indent + 2);
                let _ = writeln!(out, "{pad}\t</ml:degree>");
            }
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "if" if args.len() == 3 => {
            let _ = writeln!(out, "{pad}<ml:program>");
            let _ = writeln!(out, "{pad}\t<ml:ifThen>");
            emit_expr_xml(out, &args[0], indent + 2);
            emit_expr_xml(out, &args[1], indent + 2);
            let _ = writeln!(out, "{pad}\t</ml:ifThen>");
            let _ = writeln!(out, "{pad}\t<ml:otherwise>");
            emit_expr_xml(out, &args[2], indent + 2);
            let _ = writeln!(out, "{pad}\t</ml:otherwise>");
            let _ = writeln!(out, "{pad}</ml:program>");
        }
        "cross" if args.len() == 2 => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:crossProduct />");
            emit_expr_xml(out, &args[0], indent + 1);
            emit_expr_xml(out, &args[1], indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "transpose" if args.len() == 1 => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:transpose />");
            emit_expr_xml(out, &args[0], indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "abs" if args.len() == 1 => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:absval />");
            emit_expr_xml(out, &args[0], indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        "conj" if args.len() == 1 => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            let _ = writeln!(out, "{pad}\t<ml:conjugate />");
            emit_expr_xml(out, &args[0], indent + 1);
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
        _ => {
            let _ = writeln!(out, "{pad}<ml:apply>");
            emit_id_xml(out, name, indent + 1);
            if args.is_empty() {
                let _ = writeln!(out, "{pad}\t<ml:placeholder />");
            } else if args.len() == 1 {
                emit_expr_xml(out, &args[0], indent + 1);
            } else {
                let _ = writeln!(out, "{pad}\t<ml:sequence>");
                for a in args {
                    emit_expr_xml(out, a, indent + 2);
                }
                let _ = writeln!(out, "{pad}\t</ml:sequence>");
            }
            let _ = writeln!(out, "{pad}</ml:apply>");
        }
    }
}

fn fmt_real(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn fmt_pt(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-4 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r}")
    }
}

pub(crate) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    #[test]
    fn explanatory_ellipsis_is_display_only() {
        for tag in ["id", "real"] {
            let xml=format!(r#"<worksheet xmlns="http://schemas.mathsoft.com/worksheet30" xmlns:ml="http://schemas.mathsoft.com/math30"><regions><region region-id="1" left="0" top="0" width="100" height="20"><math disable-calc="false"><ml:apply><ml:plus/><ml:real>1</ml:real><ml:{tag}>...</ml:{tag}></ml:apply></math></region></regions></worksheet>"#);
            let sheet=import_xmcd(&xml).unwrap();
            assert_eq!(sheet.regions.len(),1);
            assert_eq!(sheet.regions[0].disable_calc,Some(true));
        }
    }

    #[test]
    fn fitting_and_optimization_operator_tags() {
        for (tag, name) in [("genfit", "genfit"), ("Maximize", "Maximize"), ("Minimize", "Minimize"), ("Polyroots", "polyroots"), ("maximize", "Maximize"), ("minimize", "Minimize")] {
            let xml = format!("<ml:apply><ml:{tag} method=\"test\"/><ml:sequence><ml:id>x</ml:id><ml:id>y</ml:id></ml:sequence></ml:apply>");
            assert_eq!(super::expr_str(&super::parse_xml(&xml).unwrap()), format!("{name}(x, y)"));
        }
        let expr = crate::math::parse_expr("prog([a; b] <- [1; 2]; a + b)").unwrap();
        let mut xml = String::new();
        super::emit_expr_xml(&mut xml, &expr, 0);
        let imported = super::expr_str(&super::parse_xml(&xml).unwrap());
        assert!(crate::math::parse_expr(&imported).is_ok(), "{imported}");
    }

    #[test]
    fn matrix_axis_operators_roundtrip() {
        for (op, fun) in [("matcol", "col"), ("matrow", "row")] {
            let xml = format!("<ml:apply><ml:{op}/><ml:id>M</ml:id><ml:real>1</ml:real></ml:apply>");
            let element = super::parse_xml(&xml).unwrap();
            assert_eq!(super::expr_str(&element), format!("{fun}(M, 1)"));
            let mut out = String::new();
            super::emit_expr_xml(&mut out, &crate::math::parse_expr(&format!("{fun}(M, 1)")).unwrap(), 0);
            assert_eq!(super::expr_str(&super::parse_xml(&out).unwrap()), format!("{fun}(M, 1)"));
        }
    }

    #[test]
    fn scale_integration_does_not_repeat_constant_extraction() {
        let env = crate::math::Env::standard();
        let expr = crate::math::parse_expr("int(c / sqrt(k * y), y)").unwrap();
        let _ = crate::symbolic::eval_symbolic(&expr, &[], &env);
    }

    use super::*;
    use std::path::Path;

    #[test]
    fn xmcd_round_trips_imaginary_literals_conjugation_and_strings() {
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 20.0, 20.0, "conj(3 + 4i) =");
        sheet.add(Kind::Math, 20.0, 60.0, "3e-5j =");
        sheet.add(Kind::Math, 20.0, 100.0, r#""  a\n\"<&>\".csv\\  " ="#);
        let xml = export_xmcd(&sheet);
        for tag in ["<ml:imag>4i</ml:imag>", "<ml:conjugate />", "<ml:str xml:space=\"preserve\">"] {
            assert!(xml.contains(tag), "{tag}");
        }
        let restored = import_xmcd(&xml).unwrap();
        let results = crate::model::calculate(&restored);
        let value = |i: usize| &results.results[&restored.regions[i].id].shown.as_ref().unwrap().value;
        assert_eq!(value(0).complex_scalar().unwrap(), (3.0, -4.0, math::NODIM));
        assert_eq!(value(1).complex_scalar().unwrap(), (0.0, 3e-5, math::NODIM));
        assert!(matches!(value(2), math::Value::Str(s) if s == "  a\n\"<&>\".csv\\  "));
    }

    #[test]
    fn xmcd_round_trips_loop_control_error_handling_and_xor() {
        let mut sheet = Sheet::default();
        sheet.add(Kind::Math, 20.0, 20.0,
            "prog(s <- 0; for(i, 1..4, prog(if(i == 1, continue); if(i == 4, break); s <- s + i)); on_error(unknown, s + (1 ⊕ 0))) =");
        let xml = export_xmcd(&sheet);
        for tag in ["<ml:break", "<ml:continue", "<ml:tryCatch", "<ml:xor"] {
            assert!(xml.contains(tag), "{tag}");
        }
        let restored = import_xmcd(&xml).unwrap();
        let region = restored.regions.iter().find(|r| r.kind == Kind::Math).unwrap();
        let results = crate::model::calculate(&restored);
        let result = &results.results[&region.id];
        assert!(result.error.is_none(), "{}: {:?}", region.text, result.error);
        assert_eq!(result.shown.as_ref().unwrap().value.scalar().unwrap(), 6.0);
    }

    #[test]
    fn import_all_reference_xmcd_files() {
        let ref_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../reference");
        let files = [
            "Быстр вал.xmcd",
            "детмаш.xmcd",
            "Подшибники.xmcd",
            "пром вал.xmcd",
            "тих вал.xmcd",
            "Турбина осевая.xmcd",
            "mcdx2xmcd/examples/RC_col.xmcd",
            "mcdx2xmcd/examples/seed.xmcd",
        ];
        for rel in files {
            let path = ref_dir.join(rel);
            let xml = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
            let sheet = import_xmcd(&xml)
                .unwrap_or_else(|e| panic!("import_xmcd failed for {rel}: {e}"));
            assert!(
                !sheet.regions.is_empty(),
                "expected non-zero regions for {rel}"
            );
            // Verify reading order is well-defined and never panics.
            let ordered = sheet.order();
            assert_eq!(ordered.len(), sheet.regions.len());
        }
    }

    #[test]
    fn roundtrip_sheet_via_xmcd() {
        let mut s = Sheet { version: 1, decimals: 4, regions: vec![], cache: None };
        s.add(Kind::Text, 40.0, 20.0, "# Beam Check\n- Load calculation");
        s.add(Kind::Math, 40.0, 60.0, "F_max := 12 kN");
        s.add(Kind::Math, 40.0, 100.0, "f(x) := x^2 / (x + 1)");
        s.add(Kind::Math, 40.0, 140.0, "F_max = N");
        s.add(Kind::Math, 40.0, 180.0, "M := [1, 2; 3, 4]");
        s.add(Kind::Math, 40.0, 220.0, "r := sqrt(9) + nthroot(3, 8)");
        s.add(Kind::Math, 40.0, 260.0, "S := sum(1 / k^2, k, 1, 10)");
        s.add(Kind::Math, 40.0, 300.0, "I := int(x^2, x, 0, 3)");

        let xml = export_xmcd(&s);
        let imported = import_xmcd(&xml).expect("round-trip import failed");
        assert_eq!(imported.decimals, 4);
        assert_eq!(imported.regions.len(), s.regions.len());

        assert_eq!(imported.regions[0].kind, Kind::Text);
        assert_eq!(imported.regions[0].text, "# Beam Check\n- Load calculation");

        for (orig, rt) in s.regions.iter().zip(&imported.regions) {
            assert_eq!(orig.kind, rt.kind);
            if orig.kind == Kind::Math {
                assert!(
                    math::parse_stmt(&rt.text).is_ok(),
                    "round-tripped math failed to parse: {:?} -> {:?}",
                    orig.text,
                    rt.text
                );
            }
        }

        // Verify column-major matrix round-trip preserves exact entries.
        let mat_region = &imported.regions[4];
        assert_eq!(mat_region.text, "M := [1, 2; 3, 4]");
        let eval_unit_region = &imported.regions[3];
        assert_eq!(eval_unit_region.text, "F_max = N");
    }

    #[test]
    fn matrix_column_major_and_align_y_ordering() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.mathsoft.com/worksheet30" xmlns:ml="http://schemas.mathsoft.com/math30">
  <settings>
    <calculation><builtInVariables array-origin="1" /></calculation>
  </settings>
  <regions>
    <region left="200" top="105" align-y="114">
      <math><ml:define><ml:id>b</ml:id><ml:apply><ml:plus/><ml:id>a</ml:id><ml:real>1</ml:real></ml:apply></ml:define></math>
    </region>
    <region left="40" top="95" align-y="113">
      <math><ml:define><ml:id>a</ml:id><ml:apply><ml:div/><ml:real>6</ml:real><ml:real>2</ml:real></ml:apply></ml:define></math>
    </region>
    <region left="40" top="160" align-y="170">
      <math><ml:define><ml:id>M</ml:id><ml:matrix rows="2" cols="3"><ml:real>1</ml:real><ml:real>4</ml:real><ml:real>2</ml:real><ml:real>5</ml:real><ml:real>3</ml:real><ml:real>6</ml:real></ml:matrix></ml:define></math>
    </region>
  </regions>
</worksheet>"#;
        let sheet = import_xmcd(xml).unwrap();
        let order = sheet.order();
        let texts: Vec<&str> = order.iter().map(|id| sheet.get(*id).unwrap().text.as_str()).collect();
        assert_eq!(texts[0], "ORIGIN := 1");
        assert_eq!(texts[1], "a := 6 / 2");
        assert_eq!(texts[2], "b := a + 1");
        assert_eq!(texts[3], "M := [1, 2, 3; 4, 5, 6]");
    }

    #[test]
    fn base64_and_gzip_roundtrip() {
        let sample = b"\x89PNG\r\n\x1a\nhello xmcd binary content!";
        let b64 = base64_encode(sample);
        let spaced = format!("  {}\n  {}  ", &b64[..8], &b64[8..]);
        assert_eq!(base64_decode(&spaced).unwrap(), sample);

        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut enc, sample).unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(gunzip(&gz).unwrap(), sample);
    }

    #[test]
    fn bystry_val_imports_images_and_plot_previews() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../reference/Быстр вал.xmcd");
        let xml = std::fs::read_to_string(&path).expect("failed to read Быстр вал.xmcd");
        let sheet = import_xmcd(&xml).expect("failed to import Быстр вал.xmcd");

        let images: Vec<&Region> =
            sheet.regions.iter().filter(|r| r.kind == Kind::Image).collect();
        assert!(images.len() >= 2, "expected at least 2 Kind::Image regions, got {}", images.len());
        for r in &images {
            let spec = r.image.as_ref().expect("Kind::Image must have ImageSpec");
            assert!(spec.w > 0.0 && spec.h > 0.0);
            let bytes = base64_decode(&spec.png_b64).expect("valid base64 PNG");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "expected valid PNG header");
        }

        let plots: Vec<&Region> =
            sheet.regions.iter().filter(|r| r.kind == Kind::Plot).collect();
        assert!(plots.len() >= 6, "expected at least 6 Kind::Plot regions, got {}", plots.len());
        let ys_list: Vec<String> = plots
            .iter()
            .map(|r| r.plot.as_ref().unwrap().ys.clone())
            .collect();
        for expected in ["M_z(x)", "M_k(x)", "M_y(x)", "M_c(x)", "M_cc(x)", "M_ct(x)"] {
            assert!(
                ys_list.iter().any(|y| y == expected),
                "expected decoded plot '{expected}', got {ys_list:?}"
            );
        }
        for r in &plots {
            let spec = r.plot.as_ref().expect("Kind::Plot must have PlotSpec");
            assert_ne!(spec.ys, "sin(x)", "plot must not use sin(x) placeholder");
            assert_eq!(spec.x, "x");
            assert_eq!(spec.xmin, "0");
            assert!(spec.xmax.contains("l_p1"), "unexpected xmax: {}", spec.xmax);
            let preview = spec
                .preview_png_b64
                .as_ref()
                .expect("expected preview_png_b64 on plot in Быстр вал.xmcd");
            let bytes = base64_decode(preview).expect("valid base64 preview PNG");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "expected valid PNG preview header");
        }

        // Verify chained comparisons + decoded plots actually calculate real curves.
        let calc = crate::model::calculate(&sheet);
        for r in &plots {
            let pdata = calc
                .results
                .get(&r.id)
                .and_then(|res| res.plot.as_ref())
                .expect("expected calculated plot data");
            assert!(pdata.error.is_none(), "plot {} error: {:?}", r.plot.as_ref().unwrap().ys, pdata.error);
            assert!(!pdata.series.is_empty(), "plot {} has empty series", r.plot.as_ref().unwrap().ys);
            let pts = &pdata.series[0].1;
            let has_nonzero = pts.iter().any(|[_, y]| y.abs() > 1e-6);
            assert!(has_nonzero, "plot {} evaluated to all zeros (chained cmp bug?)", r.plot.as_ref().unwrap().ys);
        }

        // Verify пром вал.xmcd and тих вал.xmcd plots also decode without sin(x) fallback.
        for other in ["пром вал.xmcd", "тих вал.xmcd"] {
            let opath = Path::new(env!("CARGO_MANIFEST_DIR")).join("../reference").join(other);
            let oxml = std::fs::read_to_string(&opath).unwrap();
            let osheet = import_xmcd(&oxml).unwrap();
            let oplots: Vec<_> = osheet.regions.iter().filter(|r| r.kind == Kind::Plot).collect();
            assert!(!oplots.is_empty());
            for pr in oplots {
                let sp = pr.plot.as_ref().unwrap();
                assert_ne!(sp.ys, "sin(x)");
                assert!(!sp.ys.is_empty(), "{other} plot failed to decode ys");
            }
        }
    }

    #[test]
    fn rc_col_imports_programs_as_prog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../reference/mcdx2xmcd/examples/RC_col.xmcd");
        let xml = std::fs::read_to_string(&path).expect("failed to read RC_col.xmcd");
        let sheet = import_xmcd(&xml).expect("failed to import RC_col.xmcd");

        let prog_regions: Vec<&Region> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Math && r.text.contains("prog("))
            .collect();
        assert!(
            prog_regions.len() >= 6,
            "expected >= 6 prog(...) math regions in RC_col.xmcd, got {}",
            prog_regions.len()
        );
        let all_prog_text: String = prog_regions.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n");
        assert!(all_prog_text.contains("<-"), "expected localDefine '<-' in RC_col programs");
        assert!(all_prog_text.contains("for("), "expected 'for(' in RC_col programs");
        assert!(all_prog_text.contains("if("), "expected 'if(' in RC_col programs");
        assert!(all_prog_text.contains("otherwise("), "expected 'otherwise(' in RC_col programs");
        assert!(all_prog_text.contains("return("), "expected 'return(' in RC_col programs");
    }

    #[test]
    fn image_roundtrips_via_export_import() {
        let png_bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRdummy";
        let png_b64 = base64_encode(png_bytes);

        let mut s = Sheet { version: 1, decimals: 3, regions: vec![], cache: None };
        s.regions.push(Region {
            id: 1,
            kind: Kind::Image,
            x: 50.0,
            y: 30.0,
            text: String::new(),
            plot: None,
            image: Some(ImageSpec { png_b64: png_b64.clone(), w: 250.0, h: 150.0 }),
            width: None,
            decimals: None,
            disable_calc: None,
        });
        s.regions.push(Region {
            id: 2,
            kind: Kind::Plot,
            x: 50.0,
            y: 220.0,
            text: String::new(),
            plot: Some(PlotSpec {
                preview_png_b64: Some(png_b64.clone()),
                xmcd_item_b64: Some("AAAA".into()),
                xmcd_item_encoding: Some("none".into()),
                ..PlotSpec::default()
            }),
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });

        let xml = export_xmcd(&s);
        let imported = import_xmcd(&xml).expect("round-trip import failed");
        assert_eq!(imported.regions.len(), 2);

        let img_r = &imported.regions[0];
        assert_eq!(img_r.kind, Kind::Image);
        let img = img_r.image.as_ref().expect("round-tripped ImageSpec missing");
        assert_eq!(base64_decode(&img.png_b64).unwrap(), png_bytes);
        assert!((img.w - 250.0).abs() < 0.1);
        assert!((img.h - 150.0).abs() < 0.1);

        let plot_r = &imported.regions[1];
        assert_eq!(plot_r.kind, Kind::Plot);
        let plot = plot_r.plot.as_ref().expect("round-tripped PlotSpec missing");
        assert_eq!(
            base64_decode(plot.preview_png_b64.as_ref().unwrap()).unwrap(),
            png_bytes
        );
    }

    #[test]
    fn recursive_area_rich_text_and_metadata_roundtrip() {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let png_bytes = b"\x89PNG\r\n\x1a\ngzipped_png";
        std::io::Write::write_all(&mut enc, png_bytes).unwrap();
        let gz_b64 = base64_encode(&enc.finish().unwrap());

        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ws:worksheet xmlns:ws="http://schemas.mathsoft.com/worksheet30" xmlns:ml="http://schemas.mathsoft.com/math30">
  <ws:regions>
    <ws:area>
      <ws:regions>
        <ws:region left="20" top="10" width="200" height="20" align-y="20">
          <ws:text lock-width="true"><p style="Heading 1"><f weight="bold">Section</f></p><p><f>Check </f><f style="italic">E </f><f>and <b>force</b></f></p></ws:text>
        </ws:region>
        <ws:region left="20" top="35" width="120" height="16" align-y="40">
          <ws:text lock-width="false"><p>Dynamic label</p></ws:text>
        </ws:region>
        <ws:area>
          <ws:region left="20" top="50" align-y="60">
            <ws:math disable-calc="true"><ml:eval><ml:real>3.14159</ml:real><ml:resultFormat precision="6"/></ml:eval></ws:math>
          </ws:region>
          <ws:region left="20" top="90" width="120" height="80" align-y="90">
            <ws:picture><ws:png item-idref="9" display-width="100" display-height="60"/></ws:picture>
          </ws:region>
        </ws:area>
      </ws:regions>
    </ws:area>
  </ws:regions>
  <ws:binaryContent>
    <ws:item item-id="9" content-encoding="gzip">{gz_b64}</ws:item>
  </ws:binaryContent>
</ws:worksheet>"#
        );

        let sheet = import_xmcd(&xml).expect("area import failed");
        assert_eq!(sheet.regions.len(), 4);

        let t = &sheet.regions[0];
        assert_eq!(t.kind, Kind::Text);
        assert_eq!(t.width, Some(200.0 * SCALE));
        assert_eq!(t.text, "# **Section**\nCheck *E* and **force**");

        let dyn_t = &sheet.regions[1];
        assert_eq!(dyn_t.kind, Kind::Text);
        assert_eq!(dyn_t.width, None);
        assert_eq!(dyn_t.text, "Dynamic label");

        let m = &sheet.regions[2];
        assert_eq!(m.kind, Kind::Math);
        assert_eq!(m.disable_calc, Some(true));
        assert_eq!(m.decimals, Some(6));

        let img_r = &sheet.regions[3];
        assert_eq!(img_r.kind, Kind::Image);
        let img = img_r.image.as_ref().unwrap();
        assert_eq!(base64_decode(&img.png_b64).unwrap(), png_bytes);
        assert!((img.w - 100.0 * SCALE).abs() < 0.1);
        assert!((img.h - 60.0 * SCALE).abs() < 0.1);

        // Also test prog(...) roundtrip through export_xmcd -> import_xmcd
        let mut s = Sheet::default();
        s.add(Kind::Math, 20.0, 20.0, "g(x) := prog(y <- x + 1; if(y > 0, return(y)); otherwise(return(0)))");
        let rt_xml = export_xmcd(&s);
        let rt_sheet = import_xmcd(&rt_xml).expect("prog roundtrip import failed");
        assert!(rt_sheet.regions[0].text.contains("prog("));
        assert!(math::parse_stmt(&rt_sheet.regions[0].text).is_ok());
    }

    #[test]
    fn ole_rendering_and_index_define_import_and_roundtrip() {
        let png_bytes = b"\x89PNG\r\n\x1a\nole_preview";
        let png_b64 = base64_encode(png_bytes);
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ws:worksheet xmlns:ws="http://schemas.mathsoft.com/worksheet30" xmlns:ml="http://schemas.mathsoft.com/math30">
  <ws:regions>
    <ws:region left="20" top="10" width="200" height="100" align-y="10">
      <ws:ole clsid="{{00000000-0000-0000-0000-000000000000}}" type="embedded" item-idref="1"/>
      <ws:rendering item-idref="2"/>
    </ws:region>
    <ws:region left="20" top="130" align-y="130">
      <ws:math><ml:define><ml:apply><ml:indexer/><ml:id>v</ml:id><ml:id>i</ml:id></ml:apply><ml:apply><ml:plus/><ml:real>5</ml:real><ml:id>i</ml:id></ml:apply></ml:define></ws:math>
    </ws:region>
  </ws:regions>
  <ws:binaryContent>
    <ws:item item-id="1" content-encoding="none">AAAA</ws:item>
    <ws:item item-id="2" content-encoding="none">{png_b64}</ws:item>
  </ws:binaryContent>
</ws:worksheet>"#
        );

        let sheet = import_xmcd(&xml).expect("ole + index_define import");
        assert_eq!(sheet.regions.len(), 2);
        assert_eq!(sheet.regions[0].kind, Kind::Image);
        assert_eq!(base64_decode(&sheet.regions[0].image.as_ref().unwrap().png_b64).unwrap(), png_bytes);
        assert_eq!(sheet.regions[1].text, "v[i] := 5 + i");

        let exported = export_xmcd(&sheet);
        let reimported = import_xmcd(&exported).expect("reimport index_define");
        assert_eq!(reimported.regions[1].text, "v[i] := 5 + i");
    }

    #[test]
    fn verify_mathcad15_test_worksheets() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test_worksheets");
        let results_path = dir.join("mathcad15_results.json");
        let raw = std::fs::read_to_string(&results_path).expect("read mathcad15_results.json");
        let parsed: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{FEFF}')).expect("parse mathcad15_results.json");
        let obj = parsed.as_object().expect("results object");

        let mut files: Vec<&String> = obj.keys().collect();
        files.sort();
        for fname in files {
            let load_path = if fname == "05_ode_3dplots.xmcd" && dir.join("05_ode_3dplots_mc15.xmcd").exists() {
                dir.join("05_ode_3dplots_mc15.xmcd")
            } else {
                dir.join(fname)
            };
            let xml = std::fs::read_to_string(&load_path).expect("read xmcd");
            let sheet = import_xmcd(&xml).unwrap_or_else(|e| panic!("{fname}: import failed: {e}"));
            let calc = crate::model::calculate(&sheet);
            let errs: Vec<(u64, String, String)> = sheet
                .regions
                .iter()
                .filter_map(|r| calc.results.get(&r.id).and_then(|res| res.error.as_ref()).map(|e| (r.id, r.text.clone(), e.clone())))
                .collect();
            eprintln!("=== {fname}: {} regions, {} calc errors ===", sheet.regions.len(), errs.len());
            for (id, txt, err) in &errs {
                eprintln!("  ERR r{id} [{txt}]: {err}");
            }

            let vars_map: std::collections::HashMap<&str, f64> = calc
                .vars
                .iter()
                .filter_map(|(k, s)| s.trim().parse::<f64>().ok().map(|v| (k.as_str(), v)))
                .collect();
            let vobj = obj[fname]["vars"].as_object().expect("vars object");
            let mut vnames: Vec<&String> = vobj.keys().collect();
            vnames.sort();
            for vname in vnames {
                let mc_val = vobj[vname]["mathcad15"].as_f64();
                let exp_val = vobj[vname]["expected"].as_f64();
                let cn_val = vars_map.get(vname.as_str()).copied();
                eprintln!("  {vname}: mc15={mc_val:?} expected={exp_val:?} calcnote={cn_val:?}");

                assert!(errs.is_empty(), "{fname} had calc errors: {errs:?}");
                let target = mc_val.or(exp_val).expect("target number");
                let got = cn_val.unwrap_or_else(|| panic!("{fname}: missing var {vname} in calcnote (vars={:?})", calc.vars));
                let tol = 1e-2 * target.abs().max(1.0);
                assert!(
                    (got - target).abs() <= tol,
                    "{fname} {vname}: calcnote={got} vs mc15={target}"
                );
            }
            if fname.starts_with("05_") {
                let plot3d = sheet
                    .regions
                    .iter()
                    .find(|r| r.kind == Kind::Plot && r.plot.as_ref().is_some_and(|p| p.is_3d))
                    .unwrap_or_else(|| panic!("{fname}: expected an imported 3D Plot region"));
                let pdata = calc
                    .results
                    .get(&plot3d.id)
                    .and_then(|res| res.plot.as_ref())
                    .expect("3D plot calculation result missing");
                assert!(pdata.error.is_none(), "{fname} 3D plot error: {:?}", pdata.error);
                let surf = pdata.surface.as_ref().expect("Surface3d missing");
                assert_eq!((surf.rows, surf.cols), (11, 11));
            }
        }
    }

    #[test]
    fn imports_3d_component_and_computes_surface() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ws:worksheet xmlns:ws="http://schemas.mathsoft.com/worksheet30" xmlns:ml="http://schemas.mathsoft.com/math30">
  <ws:regions>
    <ws:region left="20" top="10" width="220" height="20" align-y="20">
      <ws:math><ml:define>
        <ml:function><ml:id>z_surf</ml:id><ml:boundVars><ml:id>x</ml:id><ml:id>y</ml:id></ml:boundVars></ml:function>
        <ml:apply><ml:mult/><ml:apply><ml:id>sin</ml:id><ml:id>x</ml:id></ml:apply><ml:apply><ml:id>cos</ml:id><ml:id>y</ml:id></ml:apply></ml:apply>
      </ml:define></ws:math>
    </ws:region>
    <ws:region left="20" top="60" width="320" height="220" align-y="60">
      <ws:component clsid-buddy="62e334b8-fdda-4b2b-9bb4-48def95f2af1" item-idref="1">
        <ws:inputs><ml:id xml:space="preserve">z_surf</ml:id></ws:inputs>
        <ws:outputs/>
      </ws:component>
    </ws:region>
  </ws:regions>
</ws:worksheet>"#;

        let sheet = import_xmcd(xml).expect("3d component import");
        assert_eq!(sheet.regions.len(), 2);
        let plot_r = &sheet.regions[1];
        assert_eq!(plot_r.kind, Kind::Plot);
        let spec = plot_r.plot.as_ref().expect("3d PlotSpec");
        assert!(spec.is_3d);
        assert_eq!(spec.ys, "z_surf");

        let calc = crate::model::calculate(&sheet);
        let pdata = calc.results.get(&plot_r.id).and_then(|r| r.plot.as_ref()).expect("3d plot data");
        assert!(pdata.error.is_none(), "{:?}", pdata.error);
        let surf = pdata.surface.as_ref().expect("Surface3d");
        assert_eq!(surf.rows, 25);
        assert_eq!(surf.cols, 25);

        let exported = export_xmcd(&sheet);
        let reimported = import_xmcd(&exported).expect("3d component reimport");
        assert_eq!(reimported.regions.len(), 2);
        let rspec = reimported.regions[1].plot.as_ref().expect("reimported 3d PlotSpec");
        assert!(rspec.is_3d);
        assert_eq!(rspec.ys, "z_surf");
    }

    #[test]
    fn export_xmcd_matches_worksheet30_schema() {
        let mut sheet = Sheet::default();
        sheet.decimals = 4;
        sheet.regions.push(Region {
            id: 1,
            kind: Kind::Math,
            x: 20.0,
            y: 20.0,
            text: "a := 1 + 2 =".into(),
            plot: None,
            image: None,
            width: None,
            decimals: Some(5),
            disable_calc: None,
        });
        sheet.regions.push(Region {
            id: 2,
            kind: Kind::Math,
            x: 20.0,
            y: 60.0,
            text: "I := int(x^2, x, 0, 1)".into(),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        sheet.regions.push(Region {
            id: 3,
            kind: Kind::Math,
            x: 20.0,
            y: 100.0,
            text: "M[0, 1] := 7".into(),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        sheet.regions.push(Region {
            id: 4,
            kind: Kind::Math,
            x: 20.0,
            y: 140.0,
            text: "i := 0 .. 2".into(),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        sheet.regions.push(Region {
            id: 5,
            kind: Kind::Math,
            x: 20.0,
            y: 180.0,
            text: "U[i] := i + 1".into(),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        sheet.regions.push(Region {
            id: 6,
            kind: Kind::Math,
            x: 20.0,
            y: 220.0,
            text: "R := 10 / U^2 =".into(),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        let xml = export_xmcd(&sheet);
        assert!(xml.contains("<textRendering>"));
        assert!(xml.contains("<mathStyles>"));
        assert!(xml.contains("<editor "));
        assert!(xml.contains("<miscellaneous>"));
        assert!(xml.contains("<resultFormat numeric-only=\"true\">\n\t\t\t\t\t<general precision=\"5\" />"));
        assert!(!xml.contains("<ml:resultFormat"));
        assert!(!xml.contains("<ml:lowerBound>"));
        assert!(!xml.contains("<ml:upperBound>"));
        assert!(xml.contains("<ml:bounds>"));
        assert!(xml.contains("<ml:sequence>"));
        assert!(xml.contains("<ml:vectorize />"));

        // Verify split_range_eval splits `a[i] := expr =` into `a[i] := expr` + `a[i] =`,
        // while keeping numeric-indexed `b[1] := 5 =` inline.
        let mut s2 = Sheet::default();
        s2.add(Kind::Math, 20.0, 20.0, "i := 1 .. 2");
        s2.add(Kind::Math, 20.0, 50.0, "a[i] := i * 2 =");
        s2.add(Kind::Math, 20.0, 80.0, "b[1] := 5 =");
        let xml_off = export_xmcd_with_options(&s2, ExportOptions { split_range_eval: false });
        let xml_on = export_xmcd_with_options(&s2, ExportOptions { split_range_eval: true });
        let imp_off = import_xmcd(&xml_off).expect("reimport off");
        let imp_on = import_xmcd(&xml_on).expect("reimport on");
        assert_eq!(imp_off.regions.len(), 3);
        assert_eq!(imp_on.regions.len(), 4);
        assert_eq!(imp_on.regions[1].text, "a[i] := i * 2");
        assert_eq!(imp_on.regions[2].text, "a[i] =");
        assert_eq!(imp_on.regions[3].text, "b[1] := 5 =");
    }
}

#[cfg(test)]
mod p4_import_tests {
 use super::*;
 #[test] fn retains_explanatory_ellipsis_without_calculation() {
 let xml=r#"<worksheet xmlns:ml="http://schemas.mathsoft.com/math30"><regions><region><math><ml:apply><ml:plus/><ml:real>1</ml:real><ml:real>...</ml:real></ml:apply></math></region><region><math><ml:define><ml:id>x</ml:id><ml:real>2</ml:real></ml:define></math></region></regions></worksheet>"#;
 let sheet=import_xmcd(xml).unwrap();
 assert_eq!(sheet.regions[0].disable_calc, Some(true));
 assert!(sheet.to_text().contains("x := 2"));
 }
}


#[cfg(test)]
mod component_table_tests {
    use super::*;
    const BASE: &str = "tests/fixtures/xmcd";
    #[test]
    fn vectorized_magnitude_remains_elementwise() {
        let xml=r#"<worksheet><regions><region><math><ml:define><ml:id>specB</ml:id><ml:apply><ml:vectorize/><ml:apply><ml:ln/><ml:apply><ml:plus/><ml:apply><ml:absval/><ml:matrix rows="2" cols="2"><ml:real>1</ml:real><ml:real>2</ml:real><ml:real>3</ml:real><ml:real>4</ml:real></ml:matrix></ml:apply><ml:real>1</ml:real></ml:apply></ml:apply></ml:apply></ml:define></math></region></regions></worksheet>"#;
        let sheet=import_xmcd(xml).unwrap();
        assert!(sheet.regions[0].text.contains("abs("));
        let calc=crate::model::calculate(&sheet);
        assert!(calc.results[&sheet.regions[0].id].error.is_none());
    }
    #[test]
    fn real_input_tables() {
        for (bytes, rows, cols, first) in [
            (include_bytes!("../tests/fixtures/xmcd/linfit.bin").as_slice(), 31, 2, "1, 4.181"),
            (include_bytes!("../tests/fixtures/xmcd/association.bin").as_slice(), 14, 1, "0"),
            (include_bytes!("../tests/fixtures/xmcd/PCA.bin").as_slice(), 100, 3, "3.616"),
            (include_bytes!("../tests/fixtures/xmcd/refrindex.bin").as_slice(), 56, 2, "180"),
        ] {
            let text = decode_component_table(bytes, std::path::Path::new(BASE), false).unwrap();
            let lines: Vec<_> = text.trim_matches(['[', ']']).split("; ").collect();
            assert_eq!(lines.len(), rows);
            assert!(lines.iter().all(|l| l.split(", ").count() == cols));
            assert!(lines[0].starts_with(first), "{}", lines[0]);
        }
    }
    #[test]
    fn strings_and_region_integration() {
        let mut bytes = TABLE_GUID.to_vec();
        for n in [1u32, 1, 8, 1, 0, 0, 0, 1, 2] { bytes.extend(n.to_le_bytes()); }
        bytes.extend([0; 17]); // two placeholders and a flag
        bytes.extend(b"\x03abc\xff\xfe\xff\x01\xa9\x03");
        assert_eq!(decode_input_table(&bytes).unwrap(), "[\"abc\"; \"\u{03a9}\"]");
        for end in 0..bytes.len() { assert!(decode_input_table(&bytes[..end]).is_none()); }
        let data = base64_encode(include_bytes!("../tests/fixtures/xmcd/linfit.bin"));
        let xml = format!(r#"<worksheet><regions><region><component item-idref="1"><outputs><ml:id>data</ml:id></outputs></component></region></regions><binaryContent><item item-id="1">{data}</item></binaryContent></worksheet>"#);
        let sheet = import_xmcd(&xml).unwrap();
        assert_eq!(sheet.regions.len(), 1);
        assert_eq!(sheet.regions[0].kind, Kind::Math);
        assert!(sheet.regions[0].text.starts_with("data := [1, 4.181; 2, 4.665"));
        let calculated = crate::model::calculate(&sheet);
        assert!(calculated.results[&sheet.regions[0].id].error.is_none());
    }
    #[test]
    fn malformed_components_fall_back() {
        for bytes in [b"unknown".as_slice(), b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", include_bytes!("../tests/fixtures/xmcd/linfit.bin").get(..250).unwrap()] {
            assert!(decode_component_table(bytes, std::path::Path::new(BASE), false).is_none());
        }
        let xml = r#"<worksheet><regions><region><component item-idref="1"><outputs><ml:id>x</ml:id></outputs></component></region></regions><binaryContent><item item-id="1">AAAA</item></binaryContent></worksheet>"#;
        assert!(import_xmcd(xml).unwrap().regions.is_empty());
    }
    #[test]
    fn file_reads_require_existing_files() {
        let base = std::env::temp_dir().join(format!("calcnote-ole-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        for bytes in [include_bytes!("../tests/fixtures/xmcd/dispersion.bin").as_slice(), include_bytes!("../tests/fixtures/xmcd/histogram.bin").as_slice()] {
            assert!(decode_component_table(bytes, &base, true).is_none());
        }
        std::fs::write(base.join("ceramic.txt"), "1 2\n3 4").unwrap();
        for bytes in [include_bytes!("../tests/fixtures/xmcd/dispersion.bin").as_slice(), include_bytes!("../tests/fixtures/xmcd/histogram.bin").as_slice()] {
            assert!(decode_component_table(bytes, &base, true).unwrap().starts_with("READPRN("));
        }
        std::fs::remove_file(base.join("ceramic.txt")).unwrap();
        std::fs::remove_dir(base).unwrap();
    }
}
