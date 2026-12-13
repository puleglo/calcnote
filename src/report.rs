use crate::{
    math::{self, Value},
    model::{self, Kind, Sheet},
    plot_render, xmcd,
};
use std::path::PathBuf;

#[derive(Debug, PartialEq)]
pub enum Block {
    Text {
        text: String,
        heading: Option<u8>,
    },
    Formula {
        id: u64,
        text: String,
        table: Option<Vec<Vec<String>>>,
    },
    Figure {
        png: Vec<u8>,
        width: u32,
        height: u32,
        caption: String,
    },
}

pub struct Heading<'a> {
    pub block: usize,
    pub level: u8,
    pub title: &'a str,
}

pub fn outline(blocks: &[Block]) -> (Option<usize>, Vec<Heading<'_>>) {
    let marker = blocks.iter().position(|block| {
        matches!(block, Block::Text { heading: Some(1), text }
            if matches!(text.to_lowercase().as_str(), "содержание" | "оглавление"))
    });
    let headings = blocks
        .iter()
        .enumerate()
        .filter_map(|(block, content)| match content {
            Block::Text {
                heading: Some(level),
                text,
            } if marker != Some(block) => Some(Heading {
                block,
                level: *level,
                title: text,
            }),
            _ => None,
        })
        .collect();
    (marker, headings)
}

pub fn text_blocks(source: &str) -> impl Iterator<Item = Block> + '_ {
    source.lines().filter_map(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let parsed = model::text_heading(line);
        let text = parsed.map_or(trimmed, |(_, title)| title);
        Some(Block::Text {
            text: text.replace("**", "").replace('″', "\""),
            heading: parsed.map(|(level, _)| level),
        })
    })
}

pub(crate) fn blocks(
    sheet: &Sheet,
    include_plots: bool,
    base_dir: Option<PathBuf>,
) -> Result<(Vec<Block>, model::Calc), String> {
    let (items, calc) = calculate_items(sheet, include_plots, base_dir)?;
    Ok((items.into_iter().map(|item| item.block).collect(), calc))
}

pub struct ReportItem {
    pub region_id: u64,
    pub block: Block,
}

pub const A4_WIDTH: f32 = 595.28;
pub const A4_HEIGHT: f32 = 841.89;

pub fn margins(gost: bool) -> (f32, f32, f32, f32) {
    let mm = 72.0 / 25.4;
    if gost {
        (30.0 * mm, 15.0 * mm, 20.0 * mm, 20.0 * mm)
    } else {
        (20.0 * mm, 20.0 * mm, 20.0 * mm, 20.0 * mm)
    }
}

pub fn paginate(
    heights: impl IntoIterator<Item = f32>,
    page_height: f32,
) -> Vec<std::ops::Range<usize>> {
    let mut pages = Vec::new();
    let (mut start, mut end, mut used) = (0, 0, 0.0);
    for (index, height) in heights.into_iter().enumerate() {
        if index > start && used + height > page_height {
            pages.push(start..index);
            start = index;
            used = 0.0;
        }
        used += height;
        end = index + 1;
    }
    pages.push(start..end);
    pages
}

pub fn items(
    sheet: &Sheet,
    include_plots: bool,
    base_dir: Option<PathBuf>,
) -> Result<Vec<ReportItem>, String> {
    calculate_items(sheet, include_plots, base_dir).map(|(items, _)| items)
}

fn calculate_items(
    sheet: &Sheet,
    include_plots: bool,
    base_dir: Option<PathBuf>,
) -> Result<(Vec<ReportItem>, model::Calc), String> {
    let calc = model::calculate_in_dir(sheet, base_dir);
    let mut blocks = Vec::new();
    let mut figure = 0;
    for id in sheet.order() {
        let r = sheet.get(id).unwrap();
        let result = calc.results.get(&id);
        let mut push = |block| {
            blocks.push(ReportItem {
                region_id: id,
                block,
            })
        };
        match r.kind {
            Kind::Text => {
                for block in text_blocks(&r.text) {
                    push(block);
                }
            }
            Kind::Math if !r.text.trim().is_empty() => {
                push(formula(r, sheet.decimals, result));
            }
            Kind::Plot if include_plots => {
                let spec = r.plot.clone().unwrap_or_default();
                if let Some(data) = result.and_then(|r| r.plot.as_ref()) {
                    let png = match plot_render::render_data_png(&spec, data, 800, 500, true) {
                        Ok(png) => png,
                        Err(error) => {
                            if let Some(png) = &spec.preview_png_b64 {
                                xmcd::base64_decode(png).map_err(|e| format!("Plot {id}: {e}"))?
                            } else {
                                push(Block::Text {
                                    text: format!("{} — {error}", spec.ys),
                                    heading: None,
                                });
                                continue;
                            }
                        }
                    };
                    let (width, height) = png_size(&png)?;
                    figure += 1;
                    push(Block::Figure {
                        png,
                        width,
                        height,
                        caption: format!("Рисунок {figure} — {}", spec.ys),
                    });
                }
            }
            Kind::Image => {
                if let Some(spec) = &r.image {
                    let png = xmcd::base64_decode(&spec.png_b64)
                        .map_err(|e| format!("Image {id}: {e}"))?;
                    let (width, height) = png_size(&png).map_err(|e| format!("Image {id}: {e}"))?;
                    let title = if r.text.trim().is_empty() {
                        "Изображение"
                    } else {
                        r.text.trim()
                    };
                    figure += 1;
                    push(Block::Figure {
                        png,
                        width,
                        height,
                        caption: format!("Рисунок {figure} — {title}"),
                    });
                }
            }
            _ => {}
        }
    }
    Ok((blocks, calc))
}

pub fn formula(
    region: &model::Region,
    decimals: usize,
    result: Option<&model::RegionResult>,
) -> Block {
    let id = region.id;
    let mut formula = region.text.trim().to_owned();
    if let Some(result) = result {
        if let Some(error) = &result.error {
            formula.push_str("   [");
            formula.push_str(error);
            formula.push(']');
        }
        if let Some(expr) = &result.sym_shown {
            if let Some(math::Stmt::SymEval { expr, modifiers }) = &result.stmt {
                formula = crate::symbolic::format_expr(expr);
                if !modifiers.is_empty() {
                    formula.push_str("  [");
                    formula.push_str(&crate::symbolic::format_modifiers(modifiers));
                    formula.push(']');
                }
            }
            formula.push_str("  →  ");
            if let math::Expr::Matrix(rows) = expr
                && let Some(first) = rows.first().filter(|row| !row.is_empty())
            {
                let table = matrix_rows(rows.len(), first.len(), |r, c| {
                    crate::symbolic::format_expr(&rows[r][c])
                });
                return Block::Formula {
                    id,
                    text: formula.trim_end().into(),
                    table: Some(table),
                };
            }
            formula.push_str(&crate::symbolic::format_expr(expr));
        }
        if let Some(shown) = &result.shown {
            let dec = region.decimals.unwrap_or(decimals);
            let unit = math::unit_parts_text(&shown.unit);
            if let Value::Mat(m) = &shown.value {
                if !unit.is_empty() {
                    formula.push_str(&format!("  [{unit}]"));
                }
                let table = (m.rows > 0 && m.cols > 0).then(|| {
                    matrix_rows(m.rows, m.cols, |r, c| {
                        math::fmt_complex(m.get(r, c), m.get_imag(r, c), dec)
                    })
                });
                return Block::Formula {
                    id,
                    text: formula,
                    table,
                };
            }
            let value = match &shown.value {
                Value::Num(x, _) => math::fmt_num_text(*x, dec),
                Value::Complex(a, b, _) => math::fmt_complex(*a, *b, dec),
                Value::Str(s) => math::quote_string(s),
                Value::StrMat {..} => shown.value.string_matrix_text(),
                _ => unreachable!(),
            };
            if let Some((lhs, _)) = formula.rsplit_once('=') {
                formula = lhs.trim_end().to_string();
            }
            formula.push_str(" = ");
            formula.push_str(&value);
            if !unit.is_empty() {
                formula.push(' ');
                formula.push_str(&unit);
            }
        }
    }
    Block::Formula {
        id,
        text: formula,
        table: None,
    }
}

fn matrix_rows(
    rows: usize,
    cols: usize,
    cell: impl Fn(usize, usize) -> String,
) -> Vec<Vec<String>> {
    let (nr, nc) = (rows.min(200), cols.min(24));
    let mut output: Vec<_> = (0..nr)
        .map(|r| {
            let mut values: Vec<_> = (0..nc).map(|c| cell(r, c)).collect();
            if nc < cols {
                values.push("…".into());
            }
            values
        })
        .collect();
    if nr < rows {
        output.push(vec!["…".into(); nc + usize::from(nc < cols)]);
    }
    output
}

fn png_size(png: &[u8]) -> Result<(u32, u32), String> {
    let decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(png))
        .map_err(|e| e.to_string())?;
    Ok(image::ImageDecoder::dimensions(&decoder))
}

pub(crate) fn figure_size(width: u32, height: u32, limit_w: f64, limit_h: f64) -> (f64, f64) {
    let scale = (limit_w / width as f64)
        .min(limit_h / height as f64)
        .min(0.75);
    (width as f64 * scale, height as f64 * scale)
}

#[cfg(test)]
pub(crate) fn example_sheet() -> Sheet {
    let mut sheet = Sheet::default();
    sheet.add(
        Kind::Text,
        25.0,
        20.0,
        "# Расчёт нагрузки\nСила & давление < 3 МПа",
    );
    sheet.add(Kind::Math, 25.0, 50.0, "[1, 2; 3, 4] =");
    sheet.add(Kind::Math, 25.0, 100.0, "1/2+1/3 ->");
    sheet.add(Kind::Plot, 25.0, 150.0, "");
    sheet
}

#[cfg(test)]
#[test]
fn report_items_preserve_region_ids_and_match_blocks() {
    let mut sheet = Sheet::default();
    let formula = sheet.add(Kind::Math, 25.0, 90.0, "2+3 =");
    let text = sheet.add(Kind::Text, 25.0, 20.0, "# Заголовок\nАбзац");
    let items = items(&sheet, false, None).unwrap();
    assert_eq!(
        items.iter().map(|i| i.region_id).collect::<Vec<_>>(),
        [text, text, formula]
    );
    assert_eq!(
        items.into_iter().map(|i| i.block).collect::<Vec<_>>(),
        blocks(&sheet, false, None).unwrap().0
    );
    assert_eq!(paginate([10.0, 20.0, 20.0, 10.0], 30.0), [0..2, 2..4]);
}
