//! Word, Excel and PowerPoint files (.docx, .xlsx, .pptx), read by Picaluma itself: they are zip
//! files of XML. Picaluma takes the preview picture Office saves inside the file, or draws the
//! first page, sheet or slide itself (as a small PDF page drawn by `pdf.rs`), and reads the
//! sheets and slides for the viewer. Word documents are laid out by the viewer (docx-preview).
//! Older .doc / .xls / .ppt files are not read.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;

use image::DynamicImage;
use roxmltree::{Document, Node};
use serde::Serialize;
use zip::ZipArchive;

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Largest part read from a file (a picture, a sheet).
const PART_LIMIT: u64 = 96 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doc {
  Word,
  Excel,
  Slides,
}

pub fn doc_kind(path: &str) -> Option<Doc> {
  let ext = path.rsplit('.').next()?.to_ascii_lowercase();
  match ext.as_str() {
    "docx" | "docm" => Some(Doc::Word),
    "xlsx" | "xlsm" => Some(Doc::Excel),
    "pptx" | "pptm" | "ppsx" => Some(Doc::Slides),
    _ => None,
  }
}

type Zip = ZipArchive<File>;

fn open(path: &str) -> Result<Zip, String> {
  let f = File::open(path).map_err(|e| e.to_string())?;
  ZipArchive::new(f).map_err(|e| format!("not an Office file ({e})"))
}

fn read_bytes(z: &mut Zip, name: &str) -> Option<Vec<u8>> {
  let name = name.trim_start_matches('/');
  let e = z.by_name(name).ok()?;
  if e.size() > PART_LIMIT {
    return None;
  }
  let mut out = Vec::with_capacity(e.size() as usize);
  e.take(PART_LIMIT).read_to_end(&mut out).ok()?;
  Some(out)
}

fn read_text(z: &mut Zip, name: &str) -> Option<String> {
  String::from_utf8(read_bytes(z, name)?).ok()
}

/// One part of the file (a picture in a slide or document), for the viewer. Only media parts.
pub fn part(path: &str, name: &str) -> Result<Vec<u8>, String> {
  let name = name.trim_start_matches('/');
  if name.contains("..") || !["ppt/media/", "word/media/", "xl/media/"].iter().any(|p| name.starts_with(p)) {
    return Err("not a media part".into());
  }
  read_bytes(&mut open(path)?, name).ok_or_else(|| "no such part".into())
}

// ---------- XML helpers (namespaces are ignored: Office files use fixed prefixes) ----------

fn kids<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
  n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}
fn kid<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
  kids(n, name).next()
}
/// The first descendant with this name.
fn find<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
  n.descendants().find(|c| c.is_element() && c.tag_name().name() == name)
}
/// An attribute by its local name (w:val, val, r:id → "id" is ambiguous, see `rid`).
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
  n.attributes().find(|a| a.name() == name && a.namespace() != Some(R_NS)).map(|a| a.value())
}
/// A relationship attribute (r:id, r:embed).
fn rid<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
  n.attribute((R_NS, name))
}
fn num(n: Node, name: &str) -> Option<f32> {
  attr(n, name)?.parse().ok()
}
/// An on/off property (<w:b/>, <w:b w:val="0"/>).
fn on(n: Option<Node>) -> bool {
  n.is_some_and(|n| !matches!(attr(n, "val"), Some("0" | "false" | "off" | "none")))
}

/// Relationships of a part: id → target path inside the zip.
fn rels(z: &mut Zip, part: &str) -> HashMap<String, String> {
  let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
  let mut out = HashMap::new();
  let Some(text) = read_text(z, &format!("{dir}/_rels/{file}.rels")) else { return out };
  let Ok(doc) = Document::parse(&text) else { return out };
  for r in doc.root_element().children().filter(|c| c.is_element()) {
    if let (Some(id), Some(target)) = (r.attribute("Id"), r.attribute("Target")) {
      if r.attribute("TargetMode") == Some("External") {
        continue;
      }
      out.insert(id.to_string(), resolve(dir, target));
    }
  }
  out
}

/// A relationship target relative to `dir` ("../media/image1.png" from "ppt/slides").
fn resolve(dir: &str, target: &str) -> String {
  if let Some(abs) = target.strip_prefix('/') {
    return abs.to_string();
  }
  let mut parts: Vec<&str> = if dir.is_empty() { Vec::new() } else { dir.split('/').collect() };
  for seg in target.split('/') {
    match seg {
      ".." => {
        parts.pop();
      }
      "." | "" => {}
      s => parts.push(s),
    }
  }
  parts.join("/")
}

// ---------- Excel ----------

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
  pub name: String,
  /// Column widths in points, from column 0 (missing ones are the default).
  pub cols: Vec<f32>,
  pub rows: Vec<SheetRow>,
  /// Merged cells: first row, first column, last row, last column (from 0).
  pub merges: Vec<[u32; 4]>,
  /// More rows or columns than are shown.
  pub truncated: bool,
}

#[derive(Serialize)]
pub struct SheetRow {
  pub r: u32,
  /// Height in points, when set.
  pub h: Option<f32>,
  pub cells: Vec<SheetCell>,
}

#[derive(Serialize)]
pub struct SheetCell {
  pub c: u32,
  pub v: String,
  /// Bold text.
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  pub b: bool,
  /// Right-aligned (numbers).
  #[serde(skip_serializing_if = "std::ops::Not::not")]
  pub n: bool,
  /// Background colour (#rrggbb).
  #[serde(skip_serializing_if = "Option::is_none")]
  pub fill: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub color: Option<String>,
}

pub const MAX_ROWS: u32 = 1000;
pub const MAX_COLS: u32 = 60;
const DEFAULT_COL: f32 = 48.0;

struct CellStyle {
  fmt: String,
  bold: bool,
  fill: Option<String>,
  color: Option<String>,
}

fn builtin_format(id: u32) -> &'static str {
  match id {
    1 => "0",
    2 => "0.00",
    3 => "#,##0",
    4 => "#,##0.00",
    9 => "0%",
    10 => "0.00%",
    11 => "0.00E+00",
    14 => "yyyy-mm-dd",
    15..=17 => "yyyy-mm-dd",
    18..=21 => "hh:mm",
    22 => "yyyy-mm-dd hh:mm",
    37..=40 => "#,##0.00",
    45..=47 => "hh:mm",
    _ => "General",
  }
}

/// An ARGB / RGB colour attribute as #rrggbb.
fn argb(n: Node) -> Option<String> {
  let v = attr(n, "rgb")?;
  let hex = if v.len() == 8 { &v[2..] } else { v };
  (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_lowercase()))
}

fn styles(z: &mut Zip) -> Vec<CellStyle> {
  let Some(text) = read_text(z, "xl/styles.xml") else { return Vec::new() };
  let Ok(doc) = Document::parse(&text) else { return Vec::new() };
  let root = doc.root_element();
  let custom: HashMap<u32, String> = kid(root, "numFmts")
    .map(|f| kids(f, "numFmt").filter_map(|n| Some((num(n, "numFmtId")? as u32, attr(n, "formatCode")?.to_string()))).collect())
    .unwrap_or_default();
  let fonts: Vec<(bool, Option<String>)> = kid(root, "fonts")
    .map(|f| kids(f, "font").map(|n| (on(kid(n, "b")), kid(n, "color").and_then(argb))).collect())
    .unwrap_or_default();
  let fills: Vec<Option<String>> = kid(root, "fills")
    .map(|f| {
      kids(f, "fill")
        .map(|n| kid(n, "patternFill").filter(|p| attr(*p, "patternType") == Some("solid")).and_then(|p| kid(p, "fgColor")).and_then(argb))
        .collect()
    })
    .unwrap_or_default();
  let Some(xfs) = kid(root, "cellXfs") else { return Vec::new() };
  kids(xfs, "xf")
    .map(|xf| {
      let id = num(xf, "numFmtId").unwrap_or(0.0) as u32;
      let font = fonts.get(num(xf, "fontId").unwrap_or(0.0) as usize);
      CellStyle {
        fmt: custom.get(&id).cloned().unwrap_or_else(|| builtin_format(id).to_string()),
        bold: font.is_some_and(|f| f.0),
        color: font.and_then(|f| f.1.clone()).filter(|c| c != "#000000"),
        fill: fills.get(num(xf, "fillId").unwrap_or(0.0) as usize).cloned().flatten(),
      }
    })
    .collect()
}

/// "AB12" → (row 11, column 27), from 0.
fn cell_ref(r: &str) -> Option<(u32, u32)> {
  let split = r.find(|c: char| c.is_ascii_digit())?;
  let (letters, digits) = r.split_at(split);
  let mut col = 0u32;
  for ch in letters.chars() {
    if !ch.is_ascii_alphabetic() {
      return None;
    }
    col = col * 26 + (ch.to_ascii_uppercase() as u32 - 'A' as u32 + 1);
  }
  Some((digits.parse::<u32>().ok()?.checked_sub(1)?, col.checked_sub(1)?))
}

/// The format's first section, without quoted text, escapes and colours.
fn fmt_core(fmt: &str) -> String {
  let first = fmt.split(';').next().unwrap_or("");
  let mut out = String::new();
  let mut quoted = false;
  let mut chars = first.chars();
  while let Some(c) = chars.next() {
    match c {
      '"' => quoted = !quoted,
      '\\' => {
        chars.next();
      }
      '[' if !quoted => {
        for d in chars.by_ref() {
          if d == ']' {
            break;
          }
        }
      }
      c if !quoted => out.push(c),
      _ => {}
    }
  }
  out.to_ascii_lowercase()
}

fn excel_date(serial: f64, with_time: bool, time_only: bool) -> String {
  let days = serial.floor() as i64;
  let secs = ((serial - serial.floor()) * 86400.0).round() as i64;
  let date = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap() + chrono::Duration::days(days);
  let (h, m) = (secs / 3600, (secs % 3600) / 60);
  if time_only {
    format!("{h:02}:{m:02}")
  } else if with_time {
    format!("{} {h:02}:{m:02}", date.format("%Y-%m-%d"))
  } else {
    date.format("%Y-%m-%d").to_string()
  }
}

fn group_thousands(int: &str) -> String {
  let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
  let mut out = String::new();
  for (i, ch) in digits.chars().enumerate() {
    if i > 0 && (digits.len() - i) % 3 == 0 {
      out.push(',');
    }
    out.push(ch);
  }
  format!("{sign}{out}")
}

/// A number as the cell's format shows it (the common formats: decimals, thousands, %, dates).
fn format_number(v: f64, fmt: &str) -> String {
  let core = fmt_core(fmt);
  let is_date = core != "general" && (core.contains('y') || core.contains('d') || (core.contains('m') && !core.contains('0')) || core.contains('h'));
  if is_date {
    let time_only = !core.contains('y') && !core.contains('d');
    return excel_date(v, core.contains('h'), time_only);
  }
  if core == "general" || core.is_empty() {
    if v.fract() == 0.0 && v.abs() < 1e15 {
      return format!("{}", v as i64);
    }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    return s.to_string();
  }
  let percent = core.contains('%');
  let x = if percent { v * 100.0 } else { v };
  let decimals = core.split_once('.').map(|(_, d)| d.chars().take_while(|c| *c == '0' || *c == '#').count()).unwrap_or(0);
  let s = format!("{:.*}", decimals, x);
  let s = if core.contains(',') {
    let (int, frac) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    match frac {
      Some(f) => format!("{}.{f}", group_thousands(int)),
      None => group_thousands(int),
    }
  } else {
    s
  };
  if percent {
    format!("{s}%")
  } else {
    s
  }
}

fn shared_strings(z: &mut Zip) -> Vec<String> {
  let Some(text) = read_text(z, "xl/sharedStrings.xml") else { return Vec::new() };
  let Ok(doc) = Document::parse(&text) else { return Vec::new() };
  kids(doc.root_element(), "si").map(|si| plain_text(si, &["rPh"])).collect()
}

/// All <t> text under a node, skipping the named elements.
fn plain_text(n: Node, skip: &[&str]) -> String {
  let mut out = String::new();
  for d in n.descendants() {
    if d.is_element() && d.tag_name().name() == "t" && !d.ancestors().any(|a| skip.contains(&a.tag_name().name())) {
      out.push_str(d.text().unwrap_or(""));
    }
  }
  out
}

/// The sheets of a workbook, each cut to the first MAX_ROWS rows and MAX_COLS columns.
pub fn sheets(path: &str) -> Result<Vec<Sheet>, String> {
  let mut z = open(path)?;
  read_sheets(&mut z, usize::MAX)
}

fn read_sheets(z: &mut Zip, limit: usize) -> Result<Vec<Sheet>, String> {
  let wb = read_text(z, "xl/workbook.xml").ok_or("no workbook")?;
  let doc = Document::parse(&wb).map_err(|e| e.to_string())?;
  let rel = rels(z, "xl/workbook.xml");
  let list: Vec<(String, String)> = find(doc.root_element(), "sheets")
    .map(|s| kids(s, "sheet").filter_map(|n| Some((attr(n, "name")?.to_string(), rel.get(rid(n, "id")?)?.clone()))).collect())
    .unwrap_or_default();
  let strings = shared_strings(z);
  let styles = styles(z);
  let mut out = Vec::new();
  for (name, part) in list.into_iter().take(limit) {
    let Some(text) = read_text(z, &part) else { continue };
    let Ok(doc) = Document::parse(&text) else { continue };
    out.push(read_sheet(doc.root_element(), name, &strings, &styles));
  }
  Ok(out)
}

fn read_sheet(root: Node, name: String, strings: &[String], styles: &[CellStyle]) -> Sheet {
  let mut sheet = Sheet { name, ..Default::default() };
  if let Some(cols) = kid(root, "cols") {
    for c in kids(cols, "col") {
      let (Some(min), Some(max)) = (num(c, "min"), num(c, "max")) else { continue };
      let w = if on(Some(c)) && attr(c, "hidden").is_some_and(|h| h == "1" || h == "true") { 0.0 } else { num(c, "width").unwrap_or(8.43) * 5.6 + 4.0 };
      for i in (min as u32).max(1)..=(max as u32).min(MAX_COLS) {
        let i = (i - 1) as usize;
        if sheet.cols.len() <= i {
          sheet.cols.resize(i + 1, DEFAULT_COL);
        }
        sheet.cols[i] = w;
      }
    }
  }
  if let Some(data) = kid(root, "sheetData") {
    for (i, row) in kids(data, "row").enumerate() {
      let r = num(row, "r").map(|r| r as u32 - 1).unwrap_or(i as u32);
      if r >= MAX_ROWS {
        sheet.truncated = true;
        break;
      }
      let mut cells = Vec::new();
      for (j, c) in kids(row, "c").enumerate() {
        let col = attr(c, "r").and_then(cell_ref).map(|(_, c)| c).unwrap_or(j as u32);
        if col >= MAX_COLS {
          sheet.truncated = true;
          continue;
        }
        let style = attr(c, "s").and_then(|s| s.parse::<usize>().ok()).and_then(|s| styles.get(s));
        let raw = kid(c, "v").and_then(|v| v.text()).unwrap_or("");
        let (v, numeric) = match attr(c, "t") {
          Some("s") => (raw.parse::<usize>().ok().and_then(|i| strings.get(i)).cloned().unwrap_or_default(), false),
          Some("inlineStr") => (kid(c, "is").map(|n| plain_text(n, &["rPh"])).unwrap_or_default(), false),
          Some("b") => ((if raw == "1" { "TRUE" } else { "FALSE" }).to_string(), false),
          Some("str") | Some("e") => (raw.to_string(), false),
          _ => match raw.parse::<f64>() {
            Ok(x) => (format_number(x, style.map_or("General", |s| s.fmt.as_str())), true),
            Err(_) => (raw.to_string(), false),
          },
        };
        let fill = style.and_then(|s| s.fill.clone());
        if v.is_empty() && fill.is_none() {
          continue;
        }
        cells.push(SheetCell { c: col, v, b: style.is_some_and(|s| s.bold), n: numeric, fill, color: style.and_then(|s| s.color.clone()) });
      }
      let h = num(row, "ht").filter(|_| attr(row, "customHeight").is_some());
      if !cells.is_empty() || h.is_some() {
        sheet.rows.push(SheetRow { r, h, cells });
      }
    }
  }
  if let Some(m) = kid(root, "mergeCells") {
    for mc in kids(m, "mergeCell") {
      if let Some((a, b)) = attr(mc, "ref").and_then(|r| r.split_once(':')) {
        if let (Some((r0, c0)), Some((r1, c1))) = (cell_ref(a), cell_ref(b)) {
          if r0 < MAX_ROWS && c0 < MAX_COLS {
            sheet.merges.push([r0, c0, r1.min(MAX_ROWS - 1), c1.min(MAX_COLS - 1)]);
          }
        }
      }
    }
  }
  sheet
}

// ---------- PowerPoint ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slides {
  /// Slide size in points.
  pub w: f32,
  pub h: f32,
  pub slides: Vec<Slide>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Slide {
  pub bg: Option<String>,
  /// A background picture (a media part).
  pub bg_image: Option<String>,
  pub shapes: Vec<Shape>,
}

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
  pub x: f32,
  pub y: f32,
  pub w: f32,
  pub h: f32,
  pub rot: f32,
  pub fill: Option<String>,
  pub line: Option<String>,
  /// Rounded or oval outline.
  pub geom: Option<String>,
  /// A picture (a media part, served by `part`).
  pub image: Option<String>,
  pub paras: Vec<Para>,
  /// Vertical text position: "t", "ctr" or "b".
  pub anchor: String,
  pub table: Option<Vec<Vec<String>>>,
}

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Para {
  pub align: String,
  pub bullet: bool,
  pub level: u32,
  pub runs: Vec<Run>,
}

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Run {
  pub text: String,
  pub size: f32,
  pub bold: bool,
  pub italic: bool,
  pub underline: bool,
  pub color: Option<String>,
}

const EMU: f32 = 12700.0;

struct Theme {
  colors: HashMap<String, String>,
}

impl Theme {
  fn load(z: &mut Zip, master: &str) -> Theme {
    let mut colors = HashMap::new();
    let theme = rels(z, master).into_values().find(|t| t.contains("theme/"));
    if let Some(text) = theme.and_then(|t| read_text(z, &t)) {
      if let Ok(doc) = Document::parse(&text) {
        if let Some(cs) = find(doc.root_element(), "clrScheme") {
          for c in cs.children().filter(|c| c.is_element()) {
            let v = kid(c, "srgbClr").and_then(|n| attr(n, "val")).or_else(|| kid(c, "sysClr").and_then(|n| attr(n, "lastClr")));
            if let Some(v) = v {
              colors.insert(c.tag_name().name().to_string(), format!("#{}", v.to_ascii_lowercase()));
            }
          }
        }
      }
    }
    Theme { colors }
  }

  /// A colour element's parent (solidFill, fgClr…) as #rrggbb.
  fn color(&self, n: Node) -> Option<String> {
    if let Some(c) = kid(n, "srgbClr") {
      return attr(c, "val").map(|v| format!("#{}", v.to_ascii_lowercase()));
    }
    if let Some(c) = kid(n, "sysClr") {
      return attr(c, "lastClr").map(|v| format!("#{}", v.to_ascii_lowercase()));
    }
    if let Some(c) = kid(n, "schemeClr") {
      let name = match attr(c, "val")? {
        "tx1" => "dk1",
        "bg1" => "lt1",
        "tx2" => "dk2",
        "bg2" => "lt2",
        v => v,
      };
      return self.colors.get(name).cloned();
    }
    None
  }
}

/// A part, parsed (kept as text: roxmltree borrows it).
struct Xml {
  path: String,
  text: String,
}

impl Xml {
  fn load(z: &mut Zip, path: &str) -> Option<Xml> {
    Some(Xml { path: path.to_string(), text: read_text(z, path)? })
  }
}

/// Placeholder positions and default text sizes from a layout or master.
#[derive(Default)]
struct Placeholders {
  by_idx: HashMap<String, (f32, f32, f32, f32)>,
  by_type: HashMap<String, (f32, f32, f32, f32)>,
}

fn ph_of(sp: Node) -> Option<(String, Option<String>)> {
  let ph = sp.children().find(|c| c.tag_name().name().starts_with("nv")).and_then(|nv| kid(nv, "nvPr")).and_then(|p| kid(p, "ph"))?;
  Some((attr(ph, "type").unwrap_or("body").to_string(), attr(ph, "idx").map(str::to_string)))
}

fn xfrm_of(n: Node) -> Option<(f32, f32, f32, f32)> {
  let x = n.children().find(|c| c.tag_name().name() == "spPr" || c.tag_name().name() == "grpSpPr").and_then(|p| kid(p, "xfrm")).or_else(|| kid(n, "xfrm"))?;
  let off = kid(x, "off")?;
  let ext = kid(x, "ext")?;
  Some((num(off, "x")? / EMU, num(off, "y")? / EMU, num(ext, "cx")? / EMU, num(ext, "cy")? / EMU))
}

fn placeholders(xml: Option<&Xml>) -> Placeholders {
  let mut out = Placeholders::default();
  let Some(xml) = xml else { return out };
  let Ok(doc) = Document::parse(&xml.text) else { return out };
  for sp in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "sp") {
    let (Some((ty, idx)), Some(x)) = (ph_of(sp), xfrm_of(sp)) else { continue };
    if let Some(i) = idx {
      out.by_idx.entry(i).or_insert(x);
    }
    out.by_type.entry(ty).or_insert(x);
  }
  out
}

/// Default text sizes from the master: title, body levels 1-5, other text.
struct TextSizes {
  title: f32,
  /// The master's title alignment ("l", "ctr"…).
  title_align: Option<String>,
  body: [f32; 5],
  other: f32,
}

fn text_sizes(master: Option<&Xml>) -> TextSizes {
  let mut t = TextSizes { title: 40.0, title_align: None, body: [24.0, 20.0, 18.0, 16.0, 16.0], other: 18.0 };
  let Some(doc) = master.and_then(|m| Document::parse(&m.text).ok()) else { return t };
  let Some(styles) = find(doc.root_element(), "txStyles") else { return t };
  let size = |n: Option<Node>, lvl: &'static str| n.and_then(|s| kid(s, lvl)).and_then(|l| kid(l, "defRPr")).and_then(|r| num(r, "sz")).map(|s| s / 100.0);
  if let Some(s) = size(kid(styles, "titleStyle"), "lvl1pPr") {
    t.title = s;
  }
  t.title_align = kid(styles, "titleStyle").and_then(|s| kid(s, "lvl1pPr")).and_then(|l| attr(l, "algn")).map(str::to_string);
  for (i, lvl) in ["lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr"].iter().enumerate() {
    if let Some(s) = size(kid(styles, "bodyStyle"), lvl) {
      t.body[i] = s;
    }
  }
  if let Some(s) = size(kid(styles, "otherStyle"), "lvl1pPr") {
    t.other = s;
  }
  t
}

/// A slide, layout or master background: colour, or picture part.
fn background(xml: Option<&Xml>, theme: &Theme, z: &mut Zip) -> Option<(Option<String>, Option<String>)> {
  let xml = xml?;
  let doc = Document::parse(&xml.text).ok()?;
  let bg = find(doc.root_element(), "bg")?;
  if let Some(pr) = kid(bg, "bgPr") {
    if let Some(f) = kid(pr, "solidFill") {
      return Some((theme.color(f), None));
    }
    if let Some(b) = kid(pr, "blipFill").and_then(|f| kid(f, "blip")).and_then(|b| rid(b, "embed")) {
      return Some((None, rels(z, &xml.path).get(b).cloned()));
    }
    if let Some(g) = kid(pr, "gradFill").and_then(|g| find(g, "gs")) {
      return Some((theme.color(g), None));
    }
  }
  if let Some(r) = kid(bg, "bgRef") {
    return Some((theme.color(r), None));
  }
  None
}

/// The slides of a presentation (positions in points).
pub fn slides(path: &str) -> Result<Slides, String> {
  let mut z = open(path)?;
  read_slides(&mut z, usize::MAX)
}

fn read_slides(z: &mut Zip, limit: usize) -> Result<Slides, String> {
  let pres = read_text(z, "ppt/presentation.xml").ok_or("no presentation")?;
  let doc = Document::parse(&pres).map_err(|e| e.to_string())?;
  let root = doc.root_element();
  let (w, h) = kid(root, "sldSz").map(|s| (num(s, "cx").unwrap_or(9144000.0) / EMU, num(s, "cy").unwrap_or(6858000.0) / EMU)).unwrap_or((720.0, 540.0));
  let rel = rels(z, "ppt/presentation.xml");
  let list: Vec<String> = kid(root, "sldIdLst").map(|l| kids(l, "sldId").filter_map(|s| rel.get(rid(s, "id")?).cloned()).collect()).unwrap_or_default();
  let mut out = Slides { w, h, slides: Vec::new() };
  let mut masters: HashMap<String, (Theme, Option<Xml>)> = HashMap::new();
  for path in list.into_iter().take(limit) {
    let Some(slide) = Xml::load(z, &path) else { continue };
    let srels = rels(z, &path);
    let layout_path = srels.values().find(|t| t.contains("slideLayouts/")).cloned();
    let layout = layout_path.as_deref().and_then(|p| Xml::load(z, p));
    let master_path = layout_path.as_deref().and_then(|p| rels(z, p).into_values().find(|t| t.contains("slideMasters/")));
    let key = master_path.clone().unwrap_or_default();
    if !masters.contains_key(&key) {
      let theme = master_path.as_deref().map(|m| Theme::load(z, m)).unwrap_or(Theme { colors: HashMap::new() });
      let mx = master_path.as_deref().and_then(|p| Xml::load(z, p));
      masters.insert(key.clone(), (theme, mx));
    }
    let (theme, master) = &masters[&key];
    let ph_layout = placeholders(layout.as_ref());
    let ph_master = placeholders(master.as_ref());
    let sizes = text_sizes(master.as_ref());
    let bg = background(Some(&slide), theme, z).or_else(|| background(layout.as_ref(), theme, z)).or_else(|| background(master.as_ref(), theme, z));
    let Ok(doc) = Document::parse(&slide.text) else { continue };
    let mut s = Slide { bg: bg.as_ref().and_then(|b| b.0.clone()), bg_image: bg.and_then(|b| b.1), shapes: Vec::new() };
    if let Some(tree) = find(doc.root_element(), "spTree") {
      let ctx = SlideCtx { theme, rels: &srels, ph: [&ph_layout, &ph_master], sizes: &sizes };
      shapes(tree, &ctx, (0.0, 0.0, 1.0, 1.0), &mut s.shapes);
    }
    out.slides.push(s);
  }
  Ok(out)
}

struct SlideCtx<'a> {
  theme: &'a Theme,
  rels: &'a HashMap<String, String>,
  ph: [&'a Placeholders; 2],
  sizes: &'a TextSizes,
}

/// The shapes in a tree, with a group's transform (offset x, y and scale x, y).
fn shapes(tree: Node, ctx: &SlideCtx, t: (f32, f32, f32, f32), out: &mut Vec<Shape>) {
  let place = |x: (f32, f32, f32, f32)| (t.0 + x.0 * t.2, t.1 + x.1 * t.3, x.2 * t.2, x.3 * t.3);
  for n in tree.children().filter(|c| c.is_element()) {
    match n.tag_name().name() {
      "grpSp" => {
        let Some(x) = kid(n, "grpSpPr").and_then(|p| kid(p, "xfrm")) else { continue };
        let get = |name: &'static str, a: &str| kid(x, name).and_then(|e| num(e, a)).unwrap_or(0.0) / EMU;
        let (ox, oy, cx, cy) = (get("off", "x"), get("off", "y"), get("ext", "cx"), get("ext", "cy"));
        let (chx, chy, chcx, chcy) = (get("chOff", "x"), get("chOff", "y"), get("chExt", "cx"), get("chExt", "cy"));
        let sx = if chcx > 0.0 { cx / chcx } else { 1.0 };
        let sy = if chcy > 0.0 { cy / chcy } else { 1.0 };
        let (gx, gy, _, _) = place((ox, oy, 0.0, 0.0));
        shapes(n, ctx, (gx - chx * sx * t.2, gy - chy * sy * t.3, sx * t.2, sy * t.3), out);
      }
      "sp" | "cxnSp" => {
        let ph = ph_of(n);
        let pos = xfrm_of(n).or_else(|| {
          let (ty, idx) = ph.as_ref()?;
          ctx.ph.iter().find_map(|p| idx.as_ref().and_then(|i| p.by_idx.get(i)).or_else(|| p.by_type.get(ty)).copied())
        });
        let Some(pos) = pos else { continue };
        let (x, y, w, h) = place(pos);
        let pr = kid(n, "spPr");
        let mut shape = Shape { x, y, w, h, anchor: "t".into(), ..Default::default() };
        if let Some(pr) = pr {
          shape.rot = kid(pr, "xfrm").and_then(|x| num(x, "rot")).unwrap_or(0.0) / 60000.0;
          shape.fill = kid(pr, "solidFill").and_then(|f| ctx.theme.color(f));
          shape.line = kid(pr, "ln").filter(|l| kid(*l, "noFill").is_none()).and_then(|l| kid(l, "solidFill")).and_then(|f| ctx.theme.color(f));
          shape.geom = kid(pr, "prstGeom").and_then(|g| attr(g, "prst")).filter(|g| matches!(*g, "ellipse" | "roundRect")).map(str::to_string);
          if shape.fill.is_none() && kid(pr, "noFill").is_none() {
            // Theme style fill (a shape drawn in the theme's accent colour).
            shape.fill = kid(n, "style").and_then(|s| kid(s, "fillRef")).filter(|f| attr(*f, "idx") != Some("0")).and_then(|f| ctx.theme.color(f));
          }
          if n.tag_name().name() == "cxnSp" && shape.line.is_none() {
            shape.line = kid(n, "style").and_then(|s| kid(s, "lnRef")).and_then(|f| ctx.theme.color(f));
          }
        }
        if let Some(body) = kid(n, "txBody") {
          let kind = ph.as_ref().map(|p| p.0.as_str());
          // Text colour from the shape's theme style (white text on an accent-coloured shape).
          let style_color = kid(n, "style").and_then(|s| kid(s, "fontRef")).and_then(|f| ctx.theme.color(f));
          read_text_body(body, kind, ctx, style_color, &mut shape);
        }
        out.push(shape);
      }
      "pic" => {
        let Some(pos) = xfrm_of(n) else { continue };
        let (x, y, w, h) = place(pos);
        let image = kid(n, "blipFill").and_then(|f| kid(f, "blip")).and_then(|b| rid(b, "embed")).and_then(|id| ctx.rels.get(id)).cloned();
        out.push(Shape { x, y, w, h, image, anchor: "t".into(), ..Default::default() });
      }
      "graphicFrame" => {
        let Some(pos) = xfrm_of(n) else { continue };
        let (x, y, w, h) = place(pos);
        let Some(tbl) = find(n, "tbl") else { continue };
        let rows: Vec<Vec<String>> = kids(tbl, "tr").map(|tr| kids(tr, "tc").map(|tc| para_lines(tc).join("\n")).collect()).collect();
        out.push(Shape { x, y, w, h, table: Some(rows), anchor: "t".into(), ..Default::default() });
      }
      _ => {}
    }
  }
}

fn para_lines(n: Node) -> Vec<String> {
  n.descendants().filter(|d| d.is_element() && d.tag_name().name() == "p").map(|p| plain_text(p, &[])).collect()
}

fn read_text_body(body: Node, ph: Option<&str>, ctx: &SlideCtx, style_color: Option<String>, shape: &mut Shape) {
  let bpr = kid(body, "bodyPr");
  shape.anchor = bpr.and_then(|b| attr(b, "anchor")).unwrap_or(if matches!(ph, Some("title" | "ctrTitle")) { "ctr" } else { "t" }).to_string();
  let scale = bpr.and_then(|b| kid(b, "normAutofit")).and_then(|a| num(a, "fontScale")).map(|s| s / 100000.0).unwrap_or(1.0);
  let is_title = matches!(ph, Some("title" | "ctrTitle"));
  let is_body = matches!(ph, Some("body" | "obj")) || (ph.is_some() && !is_title && !matches!(ph, Some("dt" | "ftr" | "sldNum" | "subTitle")));
  for p in kids(body, "p") {
    let ppr = kid(p, "pPr");
    let level = ppr.and_then(|p| num(p, "lvl")).unwrap_or(0.0) as u32;
    let default_size = if is_title {
      ctx.sizes.title
    } else if is_body {
      ctx.sizes.body[(level as usize).min(4)]
    } else if ph == Some("subTitle") {
      ctx.sizes.body[0]
    } else if ph.is_some() {
      12.0
    } else {
      ctx.sizes.other
    };
    let def = ppr.and_then(|p| kid(p, "defRPr"));
    let mut para = Para {
      align: ppr
        .and_then(|p| attr(p, "algn"))
        .map(str::to_string)
        .or_else(|| if ph == Some("title") { ctx.sizes.title_align.clone() } else { None })
        .unwrap_or_else(|| (if ph == Some("ctrTitle") || ph == Some("subTitle") { "ctr" } else { "l" }).to_string()),
      bullet: is_body && ppr.and_then(|p| kid(p, "buNone")).is_none() || ppr.and_then(|p| kid(p, "buChar")).is_some(),
      level,
      runs: Vec::new(),
    };
    for r in p.children().filter(|c| c.is_element() && matches!(c.tag_name().name(), "r" | "fld" | "br")) {
      if r.tag_name().name() == "br" {
        para.runs.push(Run { text: "\n".into(), size: default_size * scale, ..Default::default() });
        continue;
      }
      let rpr = kid(r, "rPr").or(def);
      let size = rpr.and_then(|r| num(r, "sz")).map(|s| s / 100.0).unwrap_or(default_size) * scale;
      let flag = |name: &str| rpr.and_then(|r| attr(r, name)).is_some_and(|v| v == "1" || v == "true");
      para.runs.push(Run {
        text: kid(r, "t").and_then(|t| t.text()).unwrap_or("").to_string(),
        size,
        bold: flag("b"),
        italic: flag("i"),
        underline: rpr.and_then(|r| attr(r, "u")).is_some_and(|u| u != "none"),
        color: rpr.and_then(|r| kid(r, "solidFill")).and_then(|f| ctx.theme.color(f)).or_else(|| style_color.clone()),
      });
    }
    if para.runs.is_empty() {
      let size = p.children().find(|c| c.tag_name().name() == "endParaRPr").and_then(|r| num(r, "sz")).map(|s| s / 100.0).unwrap_or(default_size) * scale;
      para.runs.push(Run { text: String::new(), size, ..Default::default() });
    }
    shape.paras.push(para);
  }
}

// ---------- Word (for the preview picture only; the viewer lays documents out itself) ----------

enum Block {
  Para { text: String, size: f32, bold: bool, center: bool },
  Table(Vec<Vec<String>>),
  Image { part: Option<String>, w: f32, h: f32 },
}

struct WordPage {
  w: f32,
  h: f32,
  margin: f32,
  blocks: Vec<Block>,
}

fn read_word(z: &mut Zip) -> Result<WordPage, String> {
  let text = read_text(z, "word/document.xml").ok_or("no document")?;
  let doc = Document::parse(&text).map_err(|e| e.to_string())?;
  let body = find(doc.root_element(), "body").ok_or("no body")?;
  let rel = rels(z, "word/document.xml");
  let (mut w, mut h, mut margin) = (595.0, 842.0, 72.0);
  if let Some(sect) = kid(body, "sectPr") {
    if let Some(sz) = kid(sect, "pgSz") {
      w = num(sz, "w").map(|v| v / 20.0).unwrap_or(w);
      h = num(sz, "h").map(|v| v / 20.0).unwrap_or(h);
    }
    if let Some(m) = kid(sect, "pgMar") {
      margin = num(m, "left").map(|v| v / 20.0).unwrap_or(margin);
    }
  }
  let mut blocks = Vec::new();
  let mut chars = 0;
  for n in body.children().filter(|c| c.is_element()) {
    if chars > 6000 || blocks.len() > 120 {
      break;
    }
    match n.tag_name().name() {
      "p" => {
        for d in n.descendants().filter(|d| d.tag_name().name() == "drawing") {
          let ext = find(d, "extent");
          let (iw, ih) = ext.map(|e| (num(e, "cx").unwrap_or(0.0) / EMU, num(e, "cy").unwrap_or(0.0) / EMU)).unwrap_or((0.0, 0.0));
          let part = find(d, "blip").and_then(|b| rid(b, "embed")).and_then(|id| rel.get(id)).cloned();
          if iw > 4.0 && ih > 4.0 {
            blocks.push(Block::Image { part, w: iw, h: ih });
          }
        }
        let ppr = kid(n, "pPr");
        let style = ppr.and_then(|p| kid(p, "pStyle")).and_then(|s| attr(s, "val")).unwrap_or("").to_ascii_lowercase();
        let mut text = String::new();
        let mut size = None;
        let mut bold = false;
        for d in n.descendants().filter(|d| d.is_element()) {
          match d.tag_name().name() {
            "t" if d.parent().is_some_and(|p| p.tag_name().name() == "r") => text.push_str(d.text().unwrap_or("")),
            "tab" if d.parent().is_some_and(|p| p.tag_name().name() == "r") => text.push_str("    "),
            "br" | "cr" => text.push('\n'),
            "rPr" if d.parent().is_some_and(|p| p.tag_name().name() == "r") => {
              if size.is_none() {
                size = kid(d, "sz").and_then(|s| num(s, "val")).map(|v| v / 2.0);
              }
              bold |= on(kid(d, "b"));
            }
            _ => {}
          }
        }
        chars += text.len();
        let heading = if style.contains("title") {
          Some(24.0)
        } else if style.contains("heading1") || style == "1" {
          Some(16.0)
        } else if style.contains("heading") {
          Some(13.0)
        } else {
          None
        };
        let center = ppr.and_then(|p| kid(p, "jc")).and_then(|j| attr(j, "val")) == Some("center");
        // Lists: a bullet in front (numbered lists aren't counted in the preview).
        if !text.is_empty() && (ppr.and_then(|p| kid(p, "numPr")).is_some() || style.contains("list")) {
          text.insert_str(0, "\u{2022}  ");
        }
        blocks.push(Block::Para { text, size: size.or(heading).unwrap_or(11.0), bold: bold || heading.is_some(), center });
      }
      "tbl" => {
        let rows: Vec<Vec<String>> = kids(n, "tr").take(40).map(|tr| kids(tr, "tc").map(|tc| plain_text(tc, &["instrText", "delText"])).collect()).collect();
        chars += rows.iter().flatten().map(|c| c.len()).sum::<usize>();
        blocks.push(Block::Table(rows));
      }
      _ => {}
    }
  }
  Ok(WordPage { w, h, margin: margin.clamp(18.0, 144.0), blocks })
}

// ---------- The preview picture ----------

/// The thumbnail: the first page, sheet or slide drawn by Picaluma. When that comes out blank
/// (a slide of charts or diagrams Picaluma doesn't draw), the preview picture Office saved in the
/// file, if it shows something (files made from templates often carry a stale, blank one).
pub fn thumbnail(path: &str, edge: u32) -> Result<DynamicImage, String> {
  let kind = doc_kind(path).ok_or("not an Office file")?;
  let mut z = open(path)?;
  let pdf = match kind {
    Doc::Word => draw_word(&mut z),
    Doc::Excel => draw_sheet(&mut z),
    Doc::Slides => draw_slide(&mut z),
  };
  let drawn = pdf.and_then(|pdf| crate::pdf::render_bytes(pdf, 0, edge));
  if drawn.as_ref().is_ok_and(|img| !is_blank(img)) {
    return drawn;
  }
  for name in ["docProps/thumbnail.jpeg", "docProps/thumbnail.jpg", "docProps/thumbnail.png"] {
    if let Some(img) = read_bytes(&mut z, name).and_then(|b| image::load_from_memory(&b).ok()) {
      if img.width().max(img.height()) >= 64 && !is_blank(&img) {
        return Ok(img);
      }
    }
  }
  drawn
}

/// A picture of one flat colour (nothing drawn on it).
fn is_blank(img: &DynamicImage) -> bool {
  let small = img.thumbnail(64, 64).to_rgb8();
  let Some(first) = small.pixels().next().copied() else { return true };
  small.pixels().all(|p| p.0.iter().zip(first.0).all(|(a, b)| a.abs_diff(b) < 12))
}

/// The size of the first page or slide (points), for the library's picture size.
pub fn page_size(path: &str) -> Option<(f32, f32)> {
  let mut z = open(path).ok()?;
  match doc_kind(path)? {
    Doc::Word => read_word(&mut z).ok().map(|p| (p.w, p.h)),
    Doc::Excel => Some((842.0, 595.0)),
    Doc::Slides => {
      let pres = read_text(&mut z, "ppt/presentation.xml")?;
      let doc = Document::parse(&pres).ok()?;
      let s = kid(doc.root_element(), "sldSz")?;
      Some((num(s, "cx")? / EMU, num(s, "cy")? / EMU))
    }
  }
}

/// The number of pages (Word: unknown until laid out), sheets or slides, and the document's
/// title and author, for Properties.
pub fn properties(path: &str) -> Vec<(String, String)> {
  let mut rows = Vec::new();
  let Ok(mut z) = open(path) else { return rows };
  match doc_kind(path) {
    Some(Doc::Excel) => {
      if let Some(wb) = read_text(&mut z, "xl/workbook.xml") {
        if let Ok(doc) = Document::parse(&wb) {
          let names: Vec<String> = find(doc.root_element(), "sheets").map(|s| kids(s, "sheet").filter_map(|n| attr(n, "name").map(str::to_string)).collect()).unwrap_or_default();
          rows.push(("Sheets".into(), format!("{} ({})", names.len(), names.join(", "))));
        }
      }
    }
    Some(Doc::Slides) => {
      if let Some(p) = read_text(&mut z, "ppt/presentation.xml") {
        if let Ok(doc) = Document::parse(&p) {
          let n = kid(doc.root_element(), "sldIdLst").map(|l| kids(l, "sldId").count()).unwrap_or(0);
          rows.push(("Slides".into(), n.to_string()));
        }
      }
    }
    _ => {}
  }
  if let Some(text) = read_text(&mut z, "docProps/core.xml") {
    if let Ok(doc) = Document::parse(&text) {
      for (tag, label) in [("title", "Title"), ("subject", "Subject"), ("creator", "Author"), ("lastModifiedBy", "Last Saved By"), ("created", "Created"), ("modified", "Modified")] {
        if let Some(v) = find(doc.root_element(), tag).and_then(|n| n.text()).map(str::trim).filter(|v| !v.is_empty()) {
          let v = if matches!(tag, "created" | "modified") { v.replace('T', " ").trim_end_matches('Z').to_string() } else { v.to_string() };
          rows.push((label.into(), v));
        }
      }
    }
  }
  if let Some(text) = read_text(&mut z, "docProps/app.xml") {
    if let Ok(doc) = Document::parse(&text) {
      for (tag, label) in [("Pages", "Pages"), ("Words", "Words"), ("Application", "Made With")] {
        if let Some(v) = find(doc.root_element(), tag).and_then(|n| n.text()).map(str::trim).filter(|v| !v.is_empty() && *v != "0") {
          rows.push((label.into(), v.to_string()));
        }
      }
    }
  }
  rows
}

/// A one-page PDF drawn with the standard Helvetica fonts (Latin text only), for the preview.
struct Canvas {
  w: f32,
  h: f32,
  ops: Vec<u8>,
  images: Vec<(Vec<u8>, u32, u32)>,
}

/// Helvetica widths (1/1000 em) for ASCII 32..126.
const HELV: [u16; 95] = [
  278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722,
  722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556,
  556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Text in the fonts' WinAnsi encoding; letters it doesn't have are left out.
fn win_ansi(s: &str) -> Vec<u8> {
  s.chars()
    .filter_map(|c| match c {
      ' '..='~' => Some(c as u8),
      '\u{a0}'..='\u{ff}' => Some(c as u32 as u8),
      '€' => Some(0x80),
      '…' => Some(0x85),
      '‘' => Some(0x91),
      '’' => Some(0x92),
      '“' => Some(0x93),
      '”' => Some(0x94),
      '•' => Some(0x95),
      '–' => Some(0x96),
      '—' => Some(0x97),
      '\t' => Some(b' '),
      _ => None,
    })
    .collect()
}

fn width_of(bytes: &[u8], size: f32, bold: bool) -> f32 {
  let units: u32 = bytes.iter().map(|&b| if (32..127).contains(&b) { HELV[(b - 32) as usize] as u32 } else { 556 }).sum();
  units as f32 / 1000.0 * size * if bold { 1.06 } else { 1.0 }
}

fn hex_rgb(c: &str) -> (f32, f32, f32) {
  let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
  (((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
}

impl Canvas {
  fn new(w: f32, h: f32) -> Canvas {
    Canvas { w, h, ops: Vec::new(), images: Vec::new() }
  }
  fn op(&mut self, s: String) {
    self.ops.extend(s.as_bytes());
  }
  /// Top-left coordinates, as on the page.
  fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: (f32, f32, f32)) {
    self.op(format!("{:.3} {:.3} {:.3} rg {x:.2} {:.2} {w:.2} {h:.2} re f\n", c.0, c.1, c.2, self.h - y - h));
  }
  fn stroke(&mut self, x: f32, y: f32, w: f32, h: f32, c: (f32, f32, f32), lw: f32) {
    self.op(format!("{:.3} {:.3} {:.3} RG {lw:.2} w {x:.2} {:.2} {w:.2} {h:.2} re S\n", c.0, c.1, c.2, self.h - y - h));
  }
  fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, c: (f32, f32, f32), lw: f32) {
    self.op(format!("{:.3} {:.3} {:.3} RG {lw:.2} w {x1:.2} {:.2} m {x2:.2} {:.2} l S\n", c.0, c.1, c.2, self.h - y1, self.h - y2));
  }
  fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
    self.op(format!("q {x:.2} {:.2} {w:.2} {h:.2} re W n\n", self.h - y - h));
  }
  fn unclip(&mut self) {
    self.op("Q\n".into());
  }
  /// Text with its baseline at y.
  fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, c: (f32, f32, f32), bytes: &[u8]) {
    if bytes.is_empty() {
      return;
    }
    let mut s = Vec::with_capacity(bytes.len() + 2);
    for &b in bytes {
      if matches!(b, b'(' | b')' | b'\\') {
        s.push(b'\\');
      }
      s.push(b);
    }
    self.op(format!("BT /{} {size:.2} Tf {:.3} {:.3} {:.3} rg {x:.2} {:.2} Td (", if bold { "F2" } else { "F1" }, c.0, c.1, c.2, self.h - y));
    self.ops.extend(&s);
    self.op(") Tj ET\n".into());
  }
  /// A picture (any format the image crate reads) stretched over the box.
  fn image(&mut self, bytes: &[u8], x: f32, y: f32, w: f32, h: f32) -> bool {
    let Ok(img) = image::load_from_memory(bytes) else { return false };
    let img = if img.width().max(img.height()) > 900 { img.thumbnail(900, 900) } else { img };
    // Transparent parts on white, as on a page.
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (p, q) in rgba.pixels().zip(rgb.pixels_mut()) {
      let a = p.0[3] as u32;
      *q = image::Rgb([0, 1, 2].map(|i| ((p.0[i] as u32 * a + 255 * (255 - a)) / 255) as u8));
    }
    let mut jpeg = Vec::new();
    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85).encode_image(&rgb).is_err() {
      return false;
    }
    let i = self.images.len();
    self.images.push((jpeg, rgb.width(), rgb.height()));
    self.op(format!("q {w:.2} 0 0 {h:.2} {x:.2} {:.2} cm /Im{i} Do Q\n", self.h - y - h));
    true
  }

  fn finish(self) -> Vec<u8> {
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let n_img = self.images.len();
    let xobjects: String = (0..n_img).map(|i| format!("/Im{i} {} 0 R ", 7 + i)).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
    objs.push(
      format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> /XObject << {xobjects}>> >> >>",
        self.w, self.h
      )
      .into_bytes(),
    );
    let mut content = format!("<< /Length {} >>\nstream\n", self.ops.len()).into_bytes();
    content.extend(&self.ops);
    content.extend(b"\nendstream");
    objs.push(content);
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    for (jpeg, w, h) in self.images {
      let mut o = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", jpeg.len()).into_bytes();
      o.extend(&jpeg);
      o.extend(b"\nendstream");
      objs.push(o);
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
      offsets.push(out.len());
      out.extend(format!("{} 0 obj\n", i + 1).as_bytes());
      out.extend(o);
      out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
      out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
  }
}

/// Words wrapped to `width`; long words are cut.
fn wrap(text: &str, size: f32, bold: bool, width: f32) -> Vec<Vec<u8>> {
  let mut lines = Vec::new();
  for para in text.split('\n') {
    let mut line: Vec<u8> = Vec::new();
    for word in win_ansi(para).split(|&b| b == b' ') {
      let mut candidate = line.clone();
      if !candidate.is_empty() {
        candidate.push(b' ');
      }
      candidate.extend(word);
      if width_of(&candidate, size, bold) <= width || line.is_empty() {
        line = candidate;
        while width_of(&line, size, bold) > width && line.len() > 1 {
          // A word longer than the line: cut it.
          let mut cut = line.len() - 1;
          while cut > 1 && width_of(&line[..cut], size, bold) > width {
            cut -= 1;
          }
          lines.push(line[..cut].to_vec());
          line = line[cut..].to_vec();
        }
      } else {
        lines.push(std::mem::take(&mut line));
        line = word.to_vec();
      }
    }
    lines.push(line);
  }
  lines
}

const INK: (f32, f32, f32) = (0.1, 0.1, 0.1);

fn draw_word(z: &mut Zip) -> Result<Vec<u8>, String> {
  let page = read_word(z)?;
  let mut c = Canvas::new(page.w, page.h);
  let left = page.margin;
  let width = page.w - 2.0 * page.margin;
  let bottom = page.h - page.margin * 0.8;
  let mut y = page.margin;
  for b in &page.blocks {
    if y > bottom {
      break;
    }
    match b {
      Block::Para { text, size, bold, center } => {
        let lh = size * 1.25;
        for line in wrap(text, *size, *bold, width) {
          if y + lh > bottom {
            break;
          }
          let x = if *center { left + (width - width_of(&line, *size, *bold)) / 2.0 } else { left };
          c.text(x, y + size, *size, *bold, INK, &line);
          y += lh;
        }
        y += size * 0.45;
      }
      Block::Table(rows) => {
        let size = 8.0;
        let rh = 13.0;
        for row in rows {
          if y + rh > bottom || row.is_empty() {
            break;
          }
          let cw = width / row.len() as f32;
          for (i, cell) in row.iter().enumerate() {
            let x = left + i as f32 * cw;
            c.stroke(x, y, cw, rh, (0.55, 0.55, 0.55), 0.5);
            c.clip(x + 2.0, y, cw - 4.0, rh);
            c.text(x + 2.5, y + 9.5, size, false, INK, &win_ansi(cell));
            c.unclip();
          }
          y += rh;
        }
        y += 8.0;
      }
      Block::Image { part, w, h } => {
        let scale = (width / w).min(1.0);
        let (iw, ih) = (w * scale, h * scale);
        if y + ih > bottom {
          y = bottom;
          continue;
        }
        let drawn = part.as_ref().and_then(|p| read_bytes(z, p)).is_some_and(|bytes| c.image(&bytes, left, y, iw, ih));
        if !drawn {
          c.fill(left, y, iw, ih, (0.88, 0.9, 0.92));
        }
        y += ih + 6.0;
      }
    }
  }
  Ok(c.finish())
}

fn col_name(mut c: u32) -> String {
  let mut s = String::new();
  loop {
    s.insert(0, (b'A' + (c % 26) as u8) as char);
    if c < 26 {
      break;
    }
    c = c / 26 - 1;
  }
  s
}

fn draw_sheet(z: &mut Zip) -> Result<Vec<u8>, String> {
  let sheet = read_sheets(z, 1)?.into_iter().next().ok_or("no sheet")?;
  let (pw, ph) = (842.0, 595.0);
  let mut c = Canvas::new(pw, ph);
  let (hdr_w, row_h, hdr_h) = (28.0, 15.0, 15.0);
  let grey = (0.93, 0.93, 0.93);
  let lines = (0.8, 0.8, 0.8);
  // Column positions until the page is full.
  let mut xs = vec![hdr_w];
  while *xs.last().unwrap() < pw && xs.len() <= MAX_COLS as usize {
    let i = xs.len() - 1;
    let w = sheet.cols.get(i).copied().unwrap_or(DEFAULT_COL);
    xs.push(xs.last().unwrap() + w.max(0.0));
  }
  let rows = ((ph - hdr_h) / row_h) as u32;
  c.fill(0.0, 0.0, pw, hdr_h, grey);
  c.fill(0.0, 0.0, hdr_w, ph, grey);
  let by_row: HashMap<u32, &SheetRow> = sheet.rows.iter().map(|r| (r.r, r)).collect();
  for r in 0..rows {
    let y = hdr_h + r as f32 * row_h;
    if let Some(row) = by_row.get(&r) {
      for cell in &row.cells {
        let (Some(&x0), Some(&x1)) = (xs.get(cell.c as usize), xs.get(cell.c as usize + 1)) else { continue };
        if let Some(f) = &cell.fill {
          c.fill(x0, y, x1 - x0, row_h, hex_rgb(f));
        }
      }
    }
    c.line(0.0, y + row_h, pw, y + row_h, lines, 0.4);
    let label = (r + 1).to_string();
    c.text(hdr_w - 3.0 - width_of(label.as_bytes(), 7.0, false), y + 10.5, 7.0, false, (0.35, 0.35, 0.35), label.as_bytes());
  }
  for (i, x) in xs.iter().enumerate() {
    c.line(*x, 0.0, *x, ph, lines, 0.4);
    if i + 1 < xs.len() {
      let name = col_name(i as u32);
      let mid = (x + xs[i + 1]) / 2.0;
      c.text(mid - width_of(name.as_bytes(), 7.0, false) / 2.0, 10.5, 7.0, false, (0.35, 0.35, 0.35), name.as_bytes());
    }
  }
  for row in &sheet.rows {
    if row.r >= rows {
      break;
    }
    let y = hdr_h + row.r as f32 * row_h;
    for cell in &row.cells {
      let Some(&x0) = xs.get(cell.c as usize) else { continue };
      let bytes = win_ansi(&cell.v);
      let size = 8.0;
      let tw = width_of(&bytes, size, cell.b);
      let x1 = xs.get(cell.c as usize + 1).copied().unwrap_or(pw);
      let x = if cell.n { (x1 - 2.5 - tw).max(x0 + 2.0) } else { x0 + 2.5 };
      let color = cell.color.as_deref().map(hex_rgb).unwrap_or(INK);
      // Text runs on into empty cells to the right, as in Excel; numbers stay in their cell.
      let clip_w = if cell.n { x1 - x0 } else { pw - x0 };
      c.clip(x0, y, clip_w, row_h);
      c.text(x, y + 11.0, size, cell.b, color, &bytes);
      c.unclip();
    }
  }
  Ok(c.finish())
}

/// A line of slide text: its letters, size, bold, colour, alignment and indent.
type TextLine = (Vec<u8>, f32, bool, (f32, f32, f32), String, f32);

fn draw_slide(z: &mut Zip) -> Result<Vec<u8>, String> {
  let deck = read_slides(z, 1)?;
  let slide = deck.slides.into_iter().next().unwrap_or_default();
  let mut c = Canvas::new(deck.w, deck.h);
  c.fill(0.0, 0.0, deck.w, deck.h, slide.bg.as_deref().map(hex_rgb).unwrap_or((1.0, 1.0, 1.0)));
  if let Some(bytes) = slide.bg_image.as_ref().and_then(|p| read_bytes(z, p)) {
    c.image(&bytes, 0.0, 0.0, deck.w, deck.h);
  }
  for s in &slide.shapes {
    if let Some(f) = &s.fill {
      c.fill(s.x, s.y, s.w, s.h, hex_rgb(f));
    }
    if let Some(l) = &s.line {
      c.stroke(s.x, s.y, s.w, s.h, hex_rgb(l), 1.0);
    }
    if let Some(bytes) = s.image.as_ref().and_then(|p| read_bytes(z, p)) {
      if !c.image(&bytes, s.x, s.y, s.w, s.h) {
        c.fill(s.x, s.y, s.w, s.h, (0.88, 0.9, 0.92));
      }
    }
    if let Some(rows) = &s.table {
      let rh = (s.h / rows.len().max(1) as f32).min(28.0);
      for (r, row) in rows.iter().enumerate() {
        let cw = s.w / row.len().max(1) as f32;
        for (i, cell) in row.iter().enumerate() {
          let (x, y) = (s.x + i as f32 * cw, s.y + r as f32 * rh);
          c.stroke(x, y, cw, rh, (0.5, 0.5, 0.5), 0.6);
          c.clip(x, y, cw, rh);
          c.text(x + 4.0, y + rh * 0.65, (rh * 0.45).min(14.0), r == 0, INK, &win_ansi(cell));
          c.unclip();
        }
      }
    }
    if s.paras.iter().all(|p| p.runs.iter().all(|r| r.text.trim().is_empty())) {
      continue;
    }
    // Lines of the text box, then placed by its anchor.
    let inset = 7.0;
    let mut lines: Vec<TextLine> = Vec::new();
    for p in &s.paras {
      let size = p.runs.iter().map(|r| r.size).fold(0.0, f32::max).max(6.0);
      let bold = p.runs.first().is_some_and(|r| r.bold);
      let color = p.runs.iter().find_map(|r| r.color.as_deref()).map(hex_rgb).unwrap_or(INK);
      let indent = if p.bullet { 18.0 + p.level as f32 * 18.0 } else { 0.0 };
      let text: String = p.runs.iter().map(|r| r.text.as_str()).collect();
      for (i, line) in wrap(&text, size, bold, (s.w - 2.0 * inset - indent).max(10.0)).into_iter().enumerate() {
        let mut l = line;
        if p.bullet && i == 0 && !l.is_empty() {
          let mut b = vec![0x95, b' '];
          b.extend(l);
          l = b;
        }
        lines.push((l, size, bold, color, p.align.clone(), if i == 0 { indent - if p.bullet { 10.0 } else { 0.0 } } else { indent }));
      }
    }
    let total: f32 = lines.iter().map(|l| l.1 * 1.2).sum();
    let mut y = match s.anchor.as_str() {
      "ctr" => s.y + (s.h - total) / 2.0,
      "b" => s.y + s.h - inset - total,
      _ => s.y + inset,
    };
    for (bytes, size, bold, color, align, indent) in lines {
      let tw = width_of(&bytes, size, bold);
      let x = match align.as_str() {
        "ctr" => s.x + (s.w - tw) / 2.0,
        "r" => s.x + s.w - inset - tw,
        _ => s.x + inset + indent,
      };
      c.text(x, y + size, size, bold, color, &bytes);
      y += size * 1.2;
    }
  }
  Ok(c.finish())
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::io::Write;

  fn make_zip(path: &std::path::Path, parts: &[(&str, &str)]) {
    let f = File::create(path).unwrap();
    let mut w = zip::ZipWriter::new(f);
    for (name, body) in parts {
      w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
      w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap();
  }

  const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
  const NS: &str = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

  #[test]
  fn reads_a_workbook() {
    let dir = std::env::temp_dir().join(format!("picaluma-office-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("book.xlsx");
    make_zip(
      &p,
      &[
        ("xl/workbook.xml", &format!(r#"<workbook {NS}><sheets><sheet name="Sales" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", &format!(r#"<Relationships {RELS}><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#)),
        ("xl/sharedStrings.xml", r#"<sst><si><t>Item</t></si><si><r><t>Be</t></r><r><t>er</t></r></si></sst>"#),
        (
          "xl/styles.xml",
          r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="#,##0.00"/></numFmts><fonts><font/><font><b/></font></fonts><fills><fill/></fills><cellXfs><xf numFmtId="0" fontId="0"/><xf numFmtId="164" fontId="1"/><xf numFmtId="14" fontId="0"/><xf numFmtId="9"/></cellXfs></styleSheet>"##,
        ),
        (
          "xl/worksheets/sheet1.xml",
          r#"<worksheet><cols><col min="1" max="1" width="20"/></cols><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" s="1"><v>1234.5</v></c><c r="B2" s="2"><v>46000</v></c><c r="C2" s="3"><v>0.25</v></c></row></sheetData><mergeCells><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#,
        ),
      ],
    );
    let s = sheets(&p.to_string_lossy()).unwrap();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].name, "Sales");
    assert_eq!(s[0].rows[0].cells[1].v, "Beer");
    let r2 = &s[0].rows[1].cells;
    assert_eq!(r2[0].v, "1,234.50");
    assert!(r2[0].b && r2[0].n);
    assert_eq!(r2[1].v, "2025-12-09");
    assert_eq!(r2[2].v, "25%");
    assert_eq!(s[0].merges, vec![[0, 0, 0, 1]]);
    assert!(s[0].cols[0] > 100.0);
    let img = thumbnail(&p.to_string_lossy(), 400).unwrap();
    assert!(img.width() > 300);
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn reads_slides_and_documents() {
    let dir = std::env::temp_dir().join(format!("picaluma-office2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("deck.pptx");
    make_zip(
      &p,
      &[
        ("ppt/presentation.xml", &format!(r#"<p:presentation xmlns:p="p" {NS}><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#)),
        ("ppt/_rels/presentation.xml.rels", &format!(r#"<Relationships {RELS}><Relationship Id="rId2" Target="slides/slide1.xml"/></Relationships>"#)),
        (
          "ppt/slides/slide1.xml",
          r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="127000" y="254000"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="3200" b="1"/><a:t>Hello</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#,
        ),
      ],
    );
    let deck = slides(&p.to_string_lossy()).unwrap();
    assert_eq!((deck.w.round(), deck.h.round()), (960.0, 540.0));
    let s = &deck.slides[0].shapes[0];
    assert_eq!((s.x, s.y, s.w, s.h), (10.0, 20.0, 100.0, 50.0));
    assert_eq!(s.fill.as_deref(), Some("#ff0000"));
    assert_eq!(s.paras[0].runs[0].text, "Hello");
    assert!(s.paras[0].runs[0].bold && s.paras[0].runs[0].size == 32.0);
    assert!(thumbnail(&p.to_string_lossy(), 300).is_ok());

    let d = dir.join("letter.docx");
    make_zip(
      &d,
      &[(
        "word/document.xml",
        r#"<w:document xmlns:w="w"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Title (draft)</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Dear reader, </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>this</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:body></w:document>"#,
      )],
    );
    assert_eq!(page_size(&d.to_string_lossy()), Some((612.0, 792.0)));
    let img = thumbnail(&d.to_string_lossy(), 400).unwrap().to_rgb8();
    assert!((399..=400).contains(&img.height()));
    // Some dark text was drawn near the top.
    assert!(img.pixels().take(img.width() as usize * 120).any(|p| p.0[0] < 100));
    let _ = std::fs::remove_dir_all(&dir);
  }

  /// Draws the previews of the Office files in $OFFICE_DIR as PNGs beside them (run by hand).
  #[test]
  #[ignore]
  fn draw_previews_of_a_folder() {
    let dir = std::env::var("OFFICE_DIR").unwrap();
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
      let p = e.path().to_string_lossy().to_string();
      if doc_kind(&p).is_none() {
        continue;
      }
      let t = std::time::Instant::now();
      let img = thumbnail(&p, 800).unwrap();
      eprintln!("{p}: {}x{} in {:?}", img.width(), img.height(), t.elapsed());
      img.save(format!("{p}.png")).unwrap();
      match doc_kind(&p) {
        Some(Doc::Excel) => std::fs::write(format!("{p}.json"), serde_json::to_string(&sheets(&p).unwrap()).unwrap()).unwrap(),
        Some(Doc::Slides) => std::fs::write(format!("{p}.json"), serde_json::to_string(&slides(&p).unwrap()).unwrap()).unwrap(),
        _ => {}
      }
    }
  }
}
