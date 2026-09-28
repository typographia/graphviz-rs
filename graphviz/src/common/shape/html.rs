//! HTML-like labels — port of the parts of `lib/common/htmltable.c` (and the
//! expat-driven grammar of `lib/common/htmlparse.y`) the renderer needs:
//! parsing into the table/flow structure, `size_html_txt`, `size_html_tbl`
//! (with `processTbl`, `set_cell_widths`, `set_cell_heights`), the
//! `pos_html_*` placement, and the per-cell port lookup.
//!
//! The tag set is the grammar's: `TABLE/TR/TD` with the layout attributes,
//! `FONT`, `B/I/U/S/O/SUB/SUP`, `BR` and text runs; `IMG`, `HR`/`VR` and the
//! map-only attributes (`HREF`, `TITLE`, …) are recognized but carry no
//! geometric effect in M0.  Non-blank text before/after a `TABLE` is a syntax
//! error, as in C.
//!
//! M1 T1.5 relocation: moved verbatim from `rich/html.rs` with the shape
//! stack that sizes and ports it (`common::shape`, design §4 — html-table
//! sizing is part of the relocated stack).

use super::Pt;
use crate::common::textspan::{Font, textspan_size_from_bytes};

/// C: `UNSET_ALIGN`.
pub const UNSET_ALIGN: u8 = 0;
/// C: `DEFAULT_BORDER`/`DEFAULT_CELLPADDING`/`DEFAULT_CELLSPACING`
/// (htmltable.c:56-58).
const DEFAULT_BORDER: u8 = 1;
const DEFAULT_CELLPADDING: u8 = 2;
const DEFAULT_CELLSPACING: u8 = 2;
/// C: the `htmldata_t.flags` bits used here.
const HALIGN_RIGHT: u16 = 1 << 1;
const HALIGN_LEFT: u16 = 1 << 2;
const HALIGN_MASK: u16 = HALIGN_RIGHT | HALIGN_LEFT;
const HALIGN_TEXT: u16 = HALIGN_MASK;
const VALIGN_TOP: u16 = 1 << 3;
const VALIGN_BOTTOM: u16 = 1 << 4;
const VALIGN_MASK: u16 = VALIGN_TOP | VALIGN_BOTTOM;
const BORDER_SET: u16 = 1 << 5;
const PAD_SET: u16 = 1 << 6;
const SPACE_SET: u16 = 1 << 7;
const BALIGN_RIGHT: u16 = 1 << 8;
const BALIGN_LEFT: u16 = 1 << 9;
const BALIGN_MASK: u16 = BALIGN_RIGHT | BALIGN_LEFT;

/// C: `htmlstyle_t`.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Style {
    pub radial: bool,
    pub rounded: bool,
    pub invisible: bool,
    pub dotted: bool,
    pub dashed: bool,
}

/// C: `htmldata_t`.
#[derive(Clone, Default, Debug)]
pub struct Data {
    pub bgcolor: Option<String>,
    pub pencolor: Option<String>,
    pub border: u8,
    pub pad: u8,
    pub space: u8,
    pub sides: u8,
    pub flags: u16,
    pub width: u16,
    pub height: u16,
    pub style: Style,
    /// `PORT`: the id `html_port`/`portToTbl` match case-insensitively.
    pub port: Option<String>,
    /// `box`: `(LL, UR)`.
    pub b: (Pt, Pt),
}

/// C: `htmllabel_t`.
#[derive(Clone, Debug)]
pub enum Label {
    Tbl(Box<Tbl>),
    Txt(Box<Txt>),
}

/// C: `htmltxt_t`.
#[derive(Clone, Debug)]
pub struct Txt {
    pub spans: Vec<Span>,
    pub simple: bool,
    /// `box`: `(LL, UR)`.
    pub b: (Pt, Pt),
}

/// C: `htextspan_t`.
#[derive(Clone, Debug)]
pub struct Span {
    pub items: Vec<Item>,
    pub just: u8,
    /// `size`: the line width.
    pub size: f64,
    /// `lfsize`: the baseline-to-baseline distance.
    pub lfsize: f64,
}

/// C: `textspan_t` as htmltable stores it.
#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    pub font: Option<FontSpec>,
    pub size: Pt,
    pub yoffset_layout: f64,
    pub yoffset_centerline: f64,
}

/// The parse-time font stack entry (`textfont_t`); `None` inherits.
#[derive(Clone, Debug, Default)]
pub struct FontSpec {
    pub name: Option<String>,
    pub color: Option<String>,
    pub size: f64,
    pub flags: u32,
}

/// C: `htmltbl_t`.
#[derive(Clone, Debug, Default)]
pub struct Tbl {
    pub data: Data,
    pub cells: Vec<Cell>,
    pub row_count: usize,
    pub column_count: usize,
    pub widths: Vec<f64>,
    pub heights: Vec<f64>,
    pub cellborder: i8,
}

/// C: `htmlcell_t`.
#[derive(Clone, Debug)]
pub struct Cell {
    pub data: Data,
    pub colspan: u16,
    pub rowspan: u16,
    pub col: u16,
    pub row: u16,
    pub child: Label,
    pub hruled: bool,
    pub vruled: bool,
}

// ------------------------------------------------------------------- parsing

/// The parse state (C: `htmlparserstate_t`).
struct Parser {
    items: Vec<Item>,
    spans: Vec<Span>,
    fontstack: Vec<FontSpec>,
}

impl Default for Parser {
    fn default() -> Self {
        Parser {
            items: Vec::new(),
            spans: Vec::new(),
            fontstack: vec![FontSpec::default()],
        }
    }
}

impl Parser {
    fn cur_font(&self) -> FontSpec {
        self.fontstack.last().cloned().unwrap_or_default()
    }
    /// C: `pushFont` — inherit the unset fields of the current font.
    fn push_font(&mut self, mut f: FontSpec) {
        if let Some(cur) = self.fontstack.last() {
            if f.name.is_none() {
                f.name = cur.name.clone();
            }
            if f.color.is_none() {
                f.color = cur.color.clone();
            }
            if f.size < 0.0 {
                f.size = cur.size;
            }
            f.flags |= cur.flags;
        }
        self.fontstack.push(f);
    }
    /// C: `appendFItemList`.
    fn append_item(&mut self, text: String) {
        self.items.push(Item {
            text,
            font: Some(self.cur_font()),
            size: (0.0, 0.0),
            yoffset_layout: 0.0,
            yoffset_centerline: 0.0,
        });
    }
    /// C: `appendFLineList`.
    fn append_line(&mut self, just: u8) {
        let items: Vec<Item> = if self.items.is_empty() {
            vec![Item {
                text: String::new(),
                font: Some(self.cur_font()),
                size: (0.0, 0.0),
                yoffset_layout: 0.0,
                yoffset_centerline: 0.0,
            }]
        } else {
            std::mem::take(&mut self.items)
        };
        self.spans.push(Span {
            items,
            just,
            size: 0.0,
            lfsize: 0.0,
        });
    }
    /// C: `mkText`.
    fn finish_text(&mut self) -> Label {
        if !self.items.is_empty() {
            self.append_line(UNSET_ALIGN);
        }
        Label::Txt(Box::new(Txt {
            spans: std::mem::take(&mut self.spans),
            simple: true,
            b: ((0.0, 0.0), (0.0, 0.0)),
        }))
    }
}

/// C: `nonSpace`.
fn non_space(s: &str) -> bool {
    s.bytes().any(|c| c != b' ')
}

/// C: `parseHTML` — parse the label body.  `None` on a syntax error (C then
/// falls back to the object's name as a plain label).
pub fn parse(text: &str) -> Option<Label> {
    let mut p = Parser::default();
    let mut lx = Lexer::new(text);
    parse_label(&mut p, &mut lx, Ctx::Top)
}

/// Where a flow of text is being parsed: the whole label, or a cell body
/// (which terminates at `</TD>`).
#[derive(Clone, Copy, PartialEq)]
enum Ctx {
    Top,
    Cell,
}

/// The `html`/`fonttext`/`fonttable` productions.  `Ctx::Top` is the
/// whole-label entry point, `Ctx::Cell` a cell body.
fn parse_label(p: &mut Parser, lx: &mut Lexer<'_>, ctx: Ctx) -> Option<Label> {
    let mut pending_font = 0usize;
    loop {
        match lx.next()? {
            Tok::Text(s) => p.append_item(s),
            Tok::Br(just) => p.append_line(just),
            Tok::Font(f) => {
                p.push_font(f);
                pending_font += 1;
            }
            Tok::EndFont => {
                p.fontstack.pop();
                pending_font = pending_font.saturating_sub(1);
            }
            Tok::StyleBit(bit) => {
                let mut cur = p.cur_font();
                cur.flags |= bit;
                p.fontstack.push(cur);
                pending_font += 1;
            }
            Tok::Table(data) => {
                for item in &p.items {
                    if non_space(&item.text) {
                        return None;
                    }
                }
                p.items.clear();
                let tbl = parse_table(p, lx, data)?;
                for _ in 0..pending_font {
                    p.fontstack.pop();
                }
                let label = Label::Tbl(Box::new(tbl));
                if ctx == Ctx::Top {
                    // any trailing text must be blank (C: `opt_space`)
                    return match lx.next()? {
                        Tok::Text(s) if !non_space(&s) => Some(label),
                        Tok::Eof => Some(label),
                        _ => None,
                    };
                }
                // a cell's table is followed by its `</TD>`
                return match lx.next()? {
                    Tok::EndTd => Some(label),
                    _ => None,
                };
            }
            Tok::EndTd | Tok::EndTable => {
                let label = p.finish_text();
                for _ in 0..pending_font {
                    p.fontstack.pop();
                }
                return Some(label);
            }
            Tok::Eof => {
                let label = p.finish_text();
                for _ in 0..pending_font {
                    p.fontstack.pop();
                }
                return Some(label);
            }
            // a table can only start where a table is allowed
            Tok::Row | Tok::Cell(_, _, _) | Tok::Img(_) => return None,
        }
    }
}

/// C: the `table`/`rows`/`row`/`cells`/`cell` productions, folded into one
/// pass with `processTbl`'s row/column bookkeeping inline.
fn parse_table(p: &mut Parser, lx: &mut Lexer<'_>, data: Data) -> Option<Tbl> {
    let mut tbl = Tbl {
        data,
        cellborder: -1,
        ..Tbl::default()
    };
    let mut row: Vec<Cell> = Vec::new();
    let mut row_index = 0u16;
    let mut have_row = false;
    loop {
        let tok = lx.next()?;
        match tok {
            Tok::Text(s) => {
                if non_space(&s) {
                    return None;
                }
            }
            Tok::Row => {
                if have_row {
                    finish_row(&mut tbl, std::mem::take(&mut row), row_index);
                    row_index += 1;
                }
                have_row = true;
            }
            Tok::Cell(data, colspan, rowspan) => {
                if !have_row {
                    finish_row(&mut tbl, std::mem::take(&mut row), row_index);
                    row_index += 1;
                    have_row = true;
                }
                let child = parse_label(p, lx, Ctx::Cell)?;
                row.push(Cell {
                    data,
                    colspan,
                    rowspan,
                    col: 0,
                    row: 0,
                    child,
                    hruled: false,
                    vruled: false,
                });
            }
            Tok::EndTable => {
                if have_row {
                    finish_row(&mut tbl, std::mem::take(&mut row), row_index);
                }
                return Some(tbl);
            }
            _ => return None,
        }
    }
}

/// C: `setCell` + the `c`/`n_cols`/`n_rows` bookkeeping of `processTbl`.
fn finish_row(tbl: &mut Tbl, mut row: Vec<Cell>, r: u16) {
    let mut c = 0u16;
    for cell in &mut row {
        cell.row = r;
        cell.col = c;
        c += cell.colspan;
        tbl.column_count = tbl.column_count.max(c as usize);
    }
    tbl.row_count = tbl.row_count.max(r as usize + 1);
    tbl.cells.append(&mut row);
}

// --------------------------------------------------------------------- lexer

/// A lexer token.
enum Tok {
    Text(String),
    Br(u8),
    Font(FontSpec),
    EndFont,
    StyleBit(u32),
    Table(Data),
    EndTable,
    Row,
    /// `<TD …>` with its layout attributes and span counts.
    Cell(Data, u16, u16),
    EndTd,
    /// the `src` (recognized; user shapes are not rendered in M0)
    Img(#[allow(dead_code)] String),
    Eof,
}

/// The tag scanner standing in for expat + `htmllex.c`, with C's one-token
/// pushback.
struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    back: Option<Option<Tok>>,
}

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Self {
        Lexer {
            s: s.as_bytes(),
            i: 0,
            back: None,
        }
    }
    fn next(&mut self) -> Option<Tok> {
        if let Some(t) = self.back.take() {
            return t;
        }
        if self.i >= self.s.len() {
            return Some(Tok::Eof);
        }
        if self.s[self.i] != b'<' {
            let start = self.i;
            while self.i < self.s.len() && self.s[self.i] != b'<' {
                self.i += 1;
            }
            // C's characterData handler drops control characters, keeps the rest
            let raw = &self.s[start..self.i];
            let text: Vec<u8> = raw.iter().copied().filter(|&c| c >= b' ').collect();
            let text = decode_entities(&String::from_utf8_lossy(&text));
            return Some(Tok::Text(text));
        }
        self.i += 1;
        // an end tag's '/' sits right after '<'; it stays part of the name so
        // `</TABLE>` and `<TABLE>` stay distinct
        let end_tag = self.s.get(self.i) == Some(&b'/');
        if end_tag {
            self.i += 1;
        }
        let start = self.i;
        while self.i < self.s.len()
            && !self.s[self.i].is_ascii_whitespace()
            && self.s[self.i] != b'>'
            && self.s[self.i] != b'/'
        {
            self.i += 1;
        }
        let raw = String::from_utf8_lossy(&self.s[start..self.i]).to_ascii_lowercase();
        let name = if end_tag { format!("/{raw}") } else { raw };
        let attrs = self.scan_attrs();
        Some(match name.as_str() {
            "table" => Tok::Table(data_from_attrs(&attrs)),
            "tr" | "th" => Tok::Row,
            "td" => {
                let (colspan, rowspan) = cell_span_attrs(&attrs);
                Tok::Cell(data_from_attrs(&attrs), colspan, rowspan)
            }
            "font" => Tok::Font(font_from_attrs(&attrs)),
            "b" => Tok::StyleBit(crate::common::textspan::HTML_BF),
            "i" => Tok::StyleBit(crate::common::textspan::HTML_IF),
            "u" => Tok::StyleBit(crate::common::textspan::HTML_UL),
            "o" => Tok::StyleBit(crate::common::textspan::HTML_OL),
            "s" | "strike" => Tok::StyleBit(crate::common::textspan::HTML_S),
            "sub" => Tok::StyleBit(crate::common::textspan::HTML_SUB),
            "sup" => Tok::StyleBit(crate::common::textspan::HTML_SUP),
            "br" => Tok::Br(br_align(&attrs)),
            "img" => Tok::Img(attr_of(&attrs, "src").unwrap_or_default().to_string()),
            "/table" => Tok::EndTable,
            "/td" => Tok::EndTd,
            // every font modifier tag pops its entry from the font stack
            "/font" | "/b" | "/i" | "/u" | "/o" | "/s" | "/strike" | "/sub" | "/sup" => {
                Tok::EndFont
            }
            "html" | "/html" | "hr" | "vr" | "/br" | "/hr" | "/vr" | "/img" | "/tr" | "/th" => {
                self.next()?
            }
            _ => None?,
        })
    }
    /// Consume up to (and past) the tag's `>`, returning its attributes.
    fn scan_attrs(&mut self) -> Vec<(String, String)> {
        let mut attrs = Vec::new();
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            match self.s.get(self.i) {
                None => return attrs,
                Some(b'>') => {
                    self.i += 1;
                    return attrs;
                }
                Some(b'/') => {
                    self.i += 1;
                }
                _ => {
                    let kstart = self.i;
                    while self.i < self.s.len()
                        && !self.s[self.i].is_ascii_whitespace()
                        && self.s[self.i] != b'='
                        && self.s[self.i] != b'>'
                    {
                        self.i += 1;
                    }
                    let key = String::from_utf8_lossy(&self.s[kstart..self.i]).to_ascii_lowercase();
                    let mut val = String::new();
                    if self.s.get(self.i) == Some(&b'=') {
                        self.i += 1;
                        match self.s.get(self.i).copied() {
                            Some(q) if q == b'"' || q == b'\'' => {
                                self.i += 1;
                                let vstart = self.i;
                                while self.i < self.s.len() && self.s[self.i] != q {
                                    self.i += 1;
                                }
                                val = String::from_utf8_lossy(&self.s[vstart..self.i]).to_string();
                                self.i += 1;
                            }
                            _ => {
                                let vstart = self.i;
                                while self.i < self.s.len()
                                    && !self.s[self.i].is_ascii_whitespace()
                                    && self.s[self.i] != b'>'
                                {
                                    self.i += 1;
                                }
                                val = String::from_utf8_lossy(&self.s[vstart..self.i]).to_string();
                            }
                        }
                    }
                    attrs.push((key, val));
                }
            }
        }
    }
}

/// The model holds one char per byte (the CLI's Latin-1 projection), so an
/// entity's code point lands as the UTF-8 byte sequence expat itself emits —
/// each byte as its own char.
fn push_utf8(out: &mut String, v: u32) {
    if v <= 0x7F {
        out.push(v as u8 as char);
    } else if v <= 0x7FF {
        out.push((0xC0 | (v >> 6)) as u8 as char);
        out.push((0x80 | (v & 0x3F)) as u8 as char);
    } else if v <= 0xFFFF {
        out.push((0xE0 | (v >> 12)) as u8 as char);
        out.push((0x80 | ((v >> 6) & 0x3F)) as u8 as char);
        out.push((0x80 | (v & 0x3F)) as u8 as char);
    } else {
        out.push((0xF0 | (v >> 18)) as u8 as char);
        out.push((0x80 | ((v >> 12) & 0x3F)) as u8 as char);
        out.push((0x80 | ((v >> 6) & 0x3F)) as u8 as char);
        out.push((0x80 | (v & 0x3F)) as u8 as char);
    }
}

/// Entity decoding at the text level (expat does this for C).
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'&' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i] & 0xc0) == 0x80 {
                i += 1;
            }
            out.push_str(&s[start..i]);
            continue;
        }
        let mut j = i + 1;
        if bytes.get(j) == Some(&b'#') {
            j += 1;
            let hex = matches!(bytes.get(j), Some(b'x') | Some(b'X'));
            if hex {
                j += 1;
            }
            let ds = j;
            while j < bytes.len()
                && (if hex {
                    bytes[j].is_ascii_hexdigit()
                } else {
                    bytes[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if bytes.get(j) == Some(&b';') && j > ds {
                let cp = if hex {
                    u32::from_str_radix(&s[ds..j], 16).ok()
                } else {
                    s[ds..j].parse::<u32>().ok()
                };
                if let Some(v) = cp.filter(|v| char::from_u32(*v).is_some()) {
                    // expat decodes `&#NNN;` to the character's UTF-8 bytes
                    push_utf8(&mut out, v);
                    i = j + 1;
                    continue;
                }
            }
        } else {
            // C: `scanEntity` (utils.c:1080-1094) — the name is everything up
            // to the first `;`, accepted when its length is in 2..=8 and the
            // name is in the entities table; the `&` then stands for the
            // table's value (C rewrites `&name;` as `&#NNN;` for expat)
            let ds = j;
            while j < bytes.len() && bytes[j] != b';' {
                j += 1;
            }
            if bytes.get(j) == Some(&b';') {
                let len = j - ds;
                if (2..=8).contains(&len)
                    && let Some(v) = super::text::entity_value(&bytes[ds..j])
                {
                    push_utf8(&mut out, v);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push('&');
        i += 1;
    }
    out
}

fn attr_of<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// C: the `<BR>` ALIGN attribute.
fn br_align(attrs: &[(String, String)]) -> u8 {
    match attr_of(attrs, "align").map(|s| s.to_ascii_uppercase()) {
        Some(v) if v == "LEFT" => b'l',
        Some(v) if v == "RIGHT" => b'r',
        Some(v) if v == "CENTER" => b'n',
        _ => UNSET_ALIGN,
    }
}

/// C: the `<FONT>` attributes.
fn font_from_attrs(attrs: &[(String, String)]) -> FontSpec {
    FontSpec {
        name: attr_of(attrs, "face").map(str::to_string),
        color: attr_of(attrs, "color").map(str::to_string),
        size: attr_of(attrs, "point-size")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(-1.0),
        flags: 0,
    }
}

/// C: the `TABLE`/`TD` attributes that affect layout.
fn data_from_attrs(attrs: &[(String, String)]) -> Data {
    let mut d = Data::default();
    for (k, v) in attrs {
        match k.as_str() {
            "border" => {
                d.border = v.trim().parse().unwrap_or(DEFAULT_BORDER);
                d.flags |= BORDER_SET;
            }
            "cellpadding" => {
                d.pad = v.trim().parse().unwrap_or(DEFAULT_CELLPADDING);
                d.flags |= PAD_SET;
            }
            "cellspacing" => {
                d.space = v.trim().parse().unwrap_or(DEFAULT_CELLSPACING);
                d.flags |= SPACE_SET;
            }
            "width" => d.width = v.trim().parse().unwrap_or(0),
            "height" => d.height = v.trim().parse().unwrap_or(0),
            "bgcolor" => d.bgcolor = Some(v.to_string()),
            "color" => d.pencolor = Some(v.to_string()),
            "port" => d.port = Some(v.to_string()),
            "style" => {
                for part in v.split(',') {
                    match part.trim().to_ascii_lowercase().as_str() {
                        "rounded" => d.style.rounded = true,
                        "dashed" => d.style.dashed = true,
                        "dotted" => d.style.dotted = true,
                        "invis" | "invisible" => d.style.invisible = true,
                        "radial" => d.style.radial = true,
                        _ => {}
                    }
                }
            }
            "align" => match v.to_ascii_uppercase().as_str() {
                "LEFT" => d.flags |= HALIGN_LEFT,
                "RIGHT" => d.flags |= HALIGN_RIGHT,
                "TEXT" => d.flags |= HALIGN_TEXT,
                _ => {}
            },
            "valign" => match v.to_ascii_uppercase().as_str() {
                "TOP" => d.flags |= VALIGN_TOP,
                "BOTTOM" => d.flags |= VALIGN_BOTTOM,
                _ => {}
            },
            "balign" => match v.to_ascii_uppercase().as_str() {
                "LEFT" => d.flags |= BALIGN_LEFT,
                "RIGHT" => d.flags |= BALIGN_RIGHT,
                _ => {}
            },
            _ => {}
        }
    }
    d
}

/// The span counts of a `<TD>`.
fn cell_span_attrs(attrs: &[(String, String)]) -> (u16, u16) {
    (
        attr_of(attrs, "colspan")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1),
        attr_of(attrs, "rowspan")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1),
    )
}

// -------------------------------------------------------------------- sizing

/// The font environment (`htmlenv_t.finfo`).
#[derive(Clone)]
pub struct Env {
    pub size: f64,
    pub name: String,
    pub color: String,
}

/// C: `size_html_txt`.
pub fn size_html_txt(txt: &mut Txt, env: &Env) {
    let mut simple = true;
    let mut prev_fsize = -1.0f64;
    let mut prev_fname: Option<String> = None;

    // C's first pass: one item per span, same font size/face, no flags
    for span in &txt.spans {
        if span.items.len() > 1 {
            simple = false;
            break;
        }
        let f = span.items[0].font.clone();
        let (size, name) = match &f {
            Some(fs) => {
                if fs.flags != 0 {
                    simple = false;
                    break;
                }
                (
                    if fs.size > 0.0 { fs.size } else { env.size },
                    fs.name.clone().unwrap_or_else(|| env.name.clone()),
                )
            }
            None => (env.size, env.name.clone()),
        };
        if prev_fsize < 0.0 {
            prev_fsize = size;
        } else if size != prev_fsize {
            simple = false;
            break;
        }
        if prev_fname.is_none() {
            prev_fname = Some(name);
        } else if prev_fname.as_deref() != Some(name.as_str()) {
            simple = false;
            break;
        }
    }
    txt.simple = simple;

    let mut xsize = 0.0f64;
    let mut ysize = 0.0f64;
    let mut curbline = 0.0f64;
    let mut last_mxysize = 0.0f64;
    for (i, span) in txt.spans.iter_mut().enumerate() {
        let mut width = 0.0f64;
        let mut mxfsize = 0.0f64;
        let mut mxysize = 0.0f64;
        let mut maxoffset = 0.0f64;
        let mut maxlayout = 0.0f64;
        for item in &mut span.items {
            let m = measure_item(item, env);
            width += m.0;
            mxfsize = mxfsize.max(m.1);
            mxysize = mxysize.max(m.2);
            maxoffset = maxoffset.max(m.3);
            maxlayout = maxlayout.max(m.4);
        }
        let lsize;
        if simple {
            if i == 0 {
                span.lfsize = maxlayout + maxoffset;
            } else {
                span.lfsize = mxysize;
            }
            lsize = mxysize;
        } else {
            lsize = mxfsize;
            if i == 0 {
                span.lfsize = mxfsize - maxoffset;
            } else {
                span.lfsize = mxfsize + ysize - curbline - maxoffset;
            }
        }
        curbline += span.lfsize;
        span.size = width;
        xsize = width.max(xsize);
        ysize += lsize;
        last_mxysize = mxysize;
    }
    txt.b.1.0 = xsize;
    if txt.spans.len() == 1 {
        txt.b.1.1 = last_mxysize;
    } else {
        txt.b.1.1 = ysize;
    }
}

/// The measured values of one item: `(width, font size, size.y,
/// yoffset_centerline, yoffset_layout)`.  C keeps `mxfsize` from `tf.size`
/// (the font size) and `mxysize` from `sz.y` — two different quantities.
fn measure_item(item: &mut Item, env: &Env) -> (f64, f64, f64, f64, f64) {
    let mut tf = Font {
        name: String::new(),
        size: 0.0,
        flags: 0,
    };
    match &item.font {
        Some(f) => {
            tf.flags = f.flags;
            tf.size = if f.size > 0.0 { f.size } else { env.size };
            tf.name = f.name.clone().unwrap_or_else(|| env.name.clone());
        }
        None => {
            tf.size = env.size;
            tf.name = env.name.clone();
            tf.flags = 0;
        }
    }
    // the model holds one char per byte, so C's byte loop walks the projected
    // bytes (a decoded entity's UTF-8 bytes are that many chars here)
    let sz = textspan_size_from_bytes(&super::text::project_latin1(&item.text), &tf);
    item.size = (sz.size.0, sz.size.1);
    item.yoffset_layout = sz.yoffset_layout;
    item.yoffset_centerline = sz.yoffset_centerline;
    (
        sz.size.0,
        tf.size,
        sz.size.1,
        sz.yoffset_centerline,
        sz.yoffset_layout,
    )
}

/// C: `size_html_tbl` (+ `processTbl`'s cell sizing).
pub fn size_html_tbl(tbl: &mut Tbl, env: &Env) {
    for i in 0..tbl.cells.len() {
        let pad = if tbl.cells[i].data.flags & PAD_SET == 0 {
            DEFAULT_CELLPADDING
        } else {
            tbl.cells[i].data.pad
        };
        let border = if tbl.cells[i].data.flags & BORDER_SET == 0 {
            if tbl.cellborder >= 0 {
                tbl.cellborder as u8
            } else {
                tbl.data.border
            }
        } else {
            tbl.cells[i].data.border
        };
        tbl.cells[i].data.pad = pad;
        tbl.cells[i].data.border = border;
        let child_sz = match &mut tbl.cells[i].child {
            Label::Tbl(t) => {
                size_html_tbl(t, env);
                t.data.b.1
            }
            Label::Txt(t) => {
                size_html_txt(t, env);
                t.b.1
            }
        };
        let margin = 2.0 * (tbl.cells[i].data.pad + tbl.cells[i].data.border) as f64;
        tbl.cells[i].data.b.1 = (child_sz.0 + margin, child_sz.1 + margin);
    }
    if tbl.data.flags & SPACE_SET == 0 {
        tbl.data.space = DEFAULT_CELLSPACING;
    }
    if tbl.data.flags & BORDER_SET == 0 {
        tbl.data.border = DEFAULT_BORDER;
    }
    set_cell_widths(tbl);
    set_cell_heights(tbl);
    let mut wd =
        (tbl.column_count as f64 + 1.0) * tbl.data.space as f64 + 2.0 * tbl.data.border as f64;
    let mut ht =
        (tbl.row_count as f64 + 1.0) * tbl.data.space as f64 + 2.0 * tbl.data.border as f64;
    for i in 0..tbl.column_count {
        wd += tbl.widths[i];
    }
    for i in 0..tbl.row_count {
        ht += tbl.heights[i];
    }
    tbl.data.b.1 = (
        wd.max(tbl.data.width as f64),
        ht.max(tbl.data.height as f64),
    );
}

/// C: `set_cell_widths`.
fn set_cell_widths(tbl: &mut Tbl) {
    tbl.widths = vec![0.0; tbl.column_count + 1];
    for cell in &tbl.cells {
        if cell.colspan > 1 {
            continue;
        }
        let w = tbl.widths[cell.col as usize].max(cell.data.b.1.0);
        tbl.widths[cell.col as usize] = w;
    }
    for cell in &tbl.cells {
        if cell.colspan == 1 {
            continue;
        }
        let mut span_width = 0.0;
        for j in 0..cell.colspan as usize {
            span_width += tbl.widths[cell.col as usize + j];
        }
        let spacing = (cell.colspan - 1) as f64 * tbl.data.space as f64;
        if span_width + spacing < cell.data.b.1.0 {
            let widen_by = (cell.data.b.1.0 - spacing - span_width) / cell.colspan as f64;
            for j in 0..cell.colspan as usize {
                tbl.widths[cell.col as usize + j] += widen_by;
            }
        }
    }
    for i in 0..tbl.cells.len() {
        let (col, colspan) = (tbl.cells[i].col as usize, tbl.cells[i].colspan as usize);
        let mut min_width = 0.0;
        for j in 0..colspan {
            min_width += tbl.widths[col + j];
        }
        let spacing = (colspan - 1) as f64 * tbl.data.space as f64;
        tbl.cells[i].data.b.1.0 = tbl.cells[i].data.b.1.0.max(min_width + spacing);
    }
}

/// C: `set_cell_heights`.
fn set_cell_heights(tbl: &mut Tbl) {
    tbl.heights = vec![0.0; tbl.row_count + 1];
    for cell in &tbl.cells {
        if cell.rowspan > 1 {
            continue;
        }
        let h = tbl.heights[cell.row as usize].max(cell.data.b.1.1);
        tbl.heights[cell.row as usize] = h;
    }
    for cell in &tbl.cells {
        if cell.rowspan == 1 {
            continue;
        }
        let mut span_height = 0.0;
        for j in 0..cell.rowspan as usize {
            span_height += tbl.heights[cell.row as usize + j];
        }
        let spacing = (cell.rowspan - 1) as f64 * tbl.data.space as f64;
        if span_height + spacing < cell.data.b.1.1 {
            let by = (cell.data.b.1.1 - spacing - span_height) / cell.rowspan as f64;
            for j in 0..cell.rowspan as usize {
                tbl.heights[cell.row as usize + j] += by;
            }
        }
    }
    for i in 0..tbl.cells.len() {
        let (row, rowspan) = (tbl.cells[i].row as usize, tbl.cells[i].rowspan as usize);
        let mut min_height = 0.0;
        for j in 0..rowspan {
            min_height += tbl.heights[row + j];
        }
        let spacing = (rowspan - 1) as f64 * tbl.data.space as f64;
        tbl.cells[i].data.b.1.1 = tbl.cells[i].data.b.1.1.max(min_height + spacing);
    }
}

// --------------------------------------------------------------- positioning

/// C: `pos_html_txt`.
fn pos_html_txt(txt: &mut Txt, dflt: u8) {
    for span in &mut txt.spans {
        if span.just == UNSET_ALIGN {
            span.just = dflt;
        }
    }
}

/// C: `pos_html_tbl`.
pub fn pos_html_tbl(tbl: &mut Tbl, pos: (Pt, Pt), sides: u8) {
    let oldx = tbl.data.b.1.0;
    let mut delx = (pos.1.0 - pos.0.0 - oldx).max(0.0);
    let oldy = tbl.data.b.1.1;
    let mut dely = (pos.1.1 - pos.0.1 - oldy).max(0.0);

    let mut x = pos.0.0 + tbl.data.border as f64 + tbl.data.space as f64;
    let mut extra = delx / tbl.column_count as f64;
    let mut plus = round_i(delx - extra * tbl.column_count as f64);
    for i in 0..=tbl.column_count {
        delx = tbl.widths[i] + extra + if (i as i64) < plus { 1.0 } else { 0.0 };
        tbl.widths[i] = x;
        x += delx + tbl.data.space as f64;
    }
    let mut y = pos.1.1 - tbl.data.border as f64 - tbl.data.space as f64;
    extra = dely / tbl.row_count as f64;
    plus = round_i(dely - extra * tbl.row_count as f64);
    for i in 0..=tbl.row_count {
        dely = tbl.heights[i] + extra + if (i as i64) < plus { 1.0 } else { 0.0 };
        tbl.heights[i] = y;
        y -= dely + tbl.data.space as f64;
    }

    let boxes: Vec<((Pt, Pt), u8)> = tbl
        .cells
        .iter()
        .map(|cell| {
            let (col, colspan, row, rowspan) = (
                cell.col as usize,
                cell.colspan as usize,
                cell.row as usize,
                cell.rowspan as usize,
            );
            let mut mask = 0u8;
            if sides != 0 {
                if col == 0 {
                    mask |= super::SIDE_LEFT;
                }
                if row == 0 {
                    mask |= super::SIDE_TOP;
                }
                if col + colspan == tbl.column_count {
                    mask |= super::SIDE_RIGHT;
                }
                if row + rowspan == tbl.row_count {
                    mask |= super::SIDE_BOTTOM;
                }
            }
            (
                (
                    (
                        tbl.widths[col],
                        tbl.heights[row + rowspan] + tbl.data.space as f64,
                    ),
                    (
                        tbl.widths[col + colspan] - tbl.data.space as f64,
                        tbl.heights[row],
                    ),
                ),
                mask,
            )
        })
        .collect();
    for (i, (cbox, mask)) in boxes.into_iter().enumerate() {
        pos_html_cell(&mut tbl.cells[i], cbox, mask);
    }
    tbl.data.sides = sides;
    tbl.data.b = pos;
}

/// C: `ROUND`.
fn round_i(v: f64) -> i64 {
    v.round() as i64
}

/// C: `pos_html_cell`.
fn pos_html_cell(cell: &mut Cell, pos: (Pt, Pt), sides: u8) {
    cell.data.b = pos;
    cell.data.sides = sides;
    let mut cbox = (
        (
            pos.0.0 + cell.data.border as f64 + cell.data.pad as f64,
            pos.0.1 + cell.data.border as f64 + cell.data.pad as f64,
        ),
        (
            pos.1.0 - cell.data.border as f64 - cell.data.pad as f64,
            pos.1.1 - cell.data.border as f64 - cell.data.pad as f64,
        ),
    );
    match &mut cell.child {
        Label::Tbl(t) => pos_html_tbl(t, cbox, sides),
        Label::Txt(t) => {
            let oldsz = t.b.1;
            let delx = cbox.1.0 - cbox.0.0 - oldsz.0;
            if delx > 0.0 && (cell.data.flags & HALIGN_MASK) != HALIGN_TEXT {
                match cell.data.flags & HALIGN_MASK {
                    HALIGN_LEFT => cbox.1.0 -= delx,
                    HALIGN_RIGHT => cbox.0.0 += delx,
                    _ => {
                        cbox.0.0 += delx / 2.0;
                        cbox.1.0 -= delx / 2.0;
                    }
                }
            }
            let dely = cbox.1.1 - cbox.0.1 - oldsz.1;
            if dely > 0.0 {
                match cell.data.flags & VALIGN_MASK {
                    VALIGN_BOTTOM => cbox.1.1 -= dely,
                    VALIGN_TOP => cbox.0.1 += dely,
                    _ => {
                        cbox.0.1 += dely / 2.0;
                        cbox.1.1 -= dely / 2.0;
                    }
                }
            }
            t.b = cbox;
            let dfltalign = match cell.data.flags & BALIGN_MASK {
                BALIGN_LEFT => b'l',
                BALIGN_RIGHT => b'r',
                _ => b'n',
            };
            pos_html_txt(t, dfltalign);
        }
    }
}

/// C: `make_html_label`'s text tail — center the box and report the dimen.
pub fn finish_txt_box(txt: &mut Txt) -> (f64, f64) {
    let wd2 = txt.b.1.0 / 2.0;
    let ht2 = txt.b.1.1 / 2.0;
    txt.b = ((-wd2, -ht2), (wd2, ht2));
    (txt.b.1.0 - txt.b.0.0, txt.b.1.1 - txt.b.0.1)
}

/// C: `make_html_label`'s table tail — center, then `pos_html_tbl`.
pub fn finish_tbl_box(tbl: &mut Tbl) -> (f64, f64) {
    let wd2 = tbl.data.b.1.0 / 2.0;
    let ht2 = tbl.data.b.1.1 / 2.0;
    let b = ((-wd2, -ht2), (wd2, ht2));
    pos_html_tbl(tbl, b, super::SIDE_ALL);
    (b.1.0 - b.0.0, b.1.1 - b.0.1)
}

/// C: `portToTbl`/`portToCell` (htmltable.c:877-912) — does this table or any
/// of its cells carry a `PORT` id that matches `id` case-insensitively?
pub fn has_port_id(tbl: &Tbl, id: &str) -> bool {
    let eq = |port: &Option<String>| port.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(id));
    if eq(&tbl.data.port) {
        return true;
    }
    tbl.cells.iter().any(|cell| {
        // `portToCell`: the cell's own `PORT` first, then a nested table's
        if eq(&cell.data.port) {
            return true;
        }
        match &cell.child {
            Label::Tbl(t) => has_port_id(t, id),
            Label::Txt(_) => false,
        }
    })
}

/// C: `html_port` — the cell whose `PORT` attribute names `portname`, as a
/// node-relative box.
pub fn html_port(tbl: &Tbl, portname: &str) -> Option<(Pt, Pt)> {
    for cell in &tbl.cells {
        match &cell.child {
            Label::Tbl(t) => {
                if let Some(b) = html_port(t, portname) {
                    return Some(offset_box(b, cell.data.b));
                }
            }
            Label::Txt(_) => {}
        }
    }
    None
}

fn offset_box(b: (Pt, Pt), by: (Pt, Pt)) -> (Pt, Pt) {
    (
        (b.0.0 + by.0.0, b.0.1 + by.0.1),
        (b.1.0 + by.1.0, b.1.1 + by.1.1),
    )
}
