//! HTML-like labels — port of the parts of `lib/common/htmltable.c` (and the
use super::Pt;
use crate::cgraph::model::Graph;
use crate::common::textspan::{Font, textspan_size_from_bytes};
pub const UNSET_ALIGN: u8 = 0;
const DEFAULT_BORDER: u8 = 1;
const DEFAULT_CELLPADDING: u8 = 2;
const DEFAULT_CELLSPACING: u8 = 2;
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
pub const BORDER_LEFT: u16 = 1 << 10;
pub const BORDER_TOP: u16 = 1 << 11;
pub const BORDER_RIGHT: u16 = 1 << 12;
pub const BORDER_BOTTOM: u16 = 1 << 13;
pub const BORDER_MASK: u16 = BORDER_LEFT | BORDER_TOP | BORDER_RIGHT | BORDER_BOTTOM;
const FIXED_FLAG: u16 = 1;
const BALIGN_MASK: u16 = BALIGN_RIGHT | BALIGN_LEFT;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Style {
    pub radial: bool,
    pub rounded: bool,
    pub invisible: bool,
    pub dotted: bool,
    pub dashed: bool,
}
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
    pub port: Option<String>,
    pub gradientangle: u16,
    pub href: Option<String>,
    pub target: Option<String>,
    pub title: Option<String>,
    pub id: Option<String>,
    pub b: (Pt, Pt),
}
#[derive(Clone, Debug)]
pub enum Label {
    Tbl(Box<Tbl>),
    Txt(Box<Txt>),
    Img(Box<Image>),
}
#[derive(Clone, Debug, Default)]
pub struct Image {
    pub src: Option<String>,
    pub scale: Option<String>,
    pub effective_scale: String,
    pub b: (Pt, Pt),
    pub w: f64,
    pub h: f64,
    pub kind: Option<crate::common::usershape::Kind>,
}
#[derive(Clone, Debug)]
pub struct Txt {
    pub spans: Vec<Span>,
    pub simple: bool,
    pub b: (Pt, Pt),
}
#[derive(Clone, Debug)]
pub struct Span {
    pub items: Vec<Item>,
    pub just: u8,
    pub size: f64,
    pub lfsize: f64,
}
#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    pub font: Option<FontSpec>,
    pub size: Pt,
    pub yoffset_layout: f64,
    pub yoffset_centerline: f64,
}
#[derive(Clone, Debug, Default)]
pub struct FontSpec {
    pub name: Option<String>,
    pub color: Option<String>,
    pub size: f64,
    pub flags: u32,
}
#[derive(Clone, Debug, Default)]
pub struct Tbl {
    pub data: Data,
    pub cells: Vec<Cell>,
    pub row_count: usize,
    pub column_count: usize,
    pub widths: Vec<f64>,
    pub heights: Vec<f64>,
    pub cellborder: i8,
    pub hrule: bool,
    pub vrule: bool,
}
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
    fn push_font(&mut self, mut f: FontSpec) {
        if let Some(cur) = self.fontstack.last() {
            if f.name.is_none() {
                f.name.clone_from(&cur.name);
            }
            if f.color.is_none() {
                f.color.clone_from(&cur.color);
            }
            if f.size < 0.0 {
                f.size = cur.size;
            }
            f.flags |= cur.flags;
        }
        self.fontstack.push(f);
    }
    fn push_font_tok(&mut self, tok: Tok) {
        let mut f = self.cur_font();
        if let Tok::Font(spec) = tok {
            self.push_font(spec);
            return;
        }
        if let Tok::Style(tag) = tok {
            f.flags |= match tag {
                StyleTag::Bold => crate::common::textspan::HTML_BF,
                StyleTag::Italic => crate::common::textspan::HTML_IF,
                StyleTag::Underline => crate::common::textspan::HTML_UL,
                StyleTag::Overline => crate::common::textspan::HTML_OL,
                StyleTag::Strike => crate::common::textspan::HTML_S,
                StyleTag::Sup => crate::common::textspan::HTML_SUP,
                StyleTag::Sub => crate::common::textspan::HTML_SUB,
            };
        }
        self.fontstack.push(f);
    }
    fn item_count(&self) -> usize {
        self.items.len() + self.spans.len()
    }
    fn take_items_text(&mut self) -> String {
        let mut out = String::new();
        for item in std::mem::take(&mut self.items) {
            out.push_str(&item.text);
        }
        out
    }
    fn append_item(&mut self, text: String) {
        self.items.push(Item {
            text,
            font: Some(self.cur_font()),
            size: (0.0, 0.0),
            yoffset_layout: 0.0,
            yoffset_centerline: 0.0,
        });
    }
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
    fn finish_text_txt(&mut self) -> Txt {
        if !self.items.is_empty() {
            self.append_line(UNSET_ALIGN);
        }
        Txt {
            spans: std::mem::take(&mut self.spans),
            simple: true,
            b: ((0.0, 0.0), (0.0, 0.0)),
        }
    }
}
fn non_space(s: &str) -> bool {
    s.bytes().any(|c| c != b' ')
}
pub struct HtmlDiag {
    pub warn: bool,
    raises: u32,
    pub error: bool,
    pub loud: bool,
}
impl HtmlDiag {
    pub fn new(loud: bool) -> Self {
        if !loud {
            QUIET_PASSES.with(|q| q.set(q.get() + 1));
        }
        HtmlDiag {
            warn: false,
            error: false,
            raises: 0,
            loud,
        }
    }
    fn warn(&mut self, text: &str) {
        self.warn = true;
        self.raises += 1;
        if self.loud {
            crate::common::warn_stderr(text);
        }
    }
    fn error(&mut self, text: &str) {
        if self.error {
            return;
        }
        self.error = true;
        self.raises += 1;
        if self.loud {
            crate::common::err_stderr(text);
        }
    }
    fn raw_error(&mut self, text: &str) {
        self.raises += 1;
        if self.loud {
            crate::common::err_stderr(text);
        }
    }
    fn raw_warn(&mut self, text: &str) {
        self.raises += 1;
        if self.loud {
            crate::common::warn_stderr(text);
        }
    }
    pub fn prev(&mut self, text: &str) {
        if self.loud {
            crate::common::prev_stderr(text);
        }
    }
    pub fn raised(&self) -> bool {
        self.error || self.warn || SIZING_RAISED.with(|r| r.replace(false))
    }
    pub fn mark(&self) -> u32 {
        self.raises
    }
    pub fn since(&self, mark: u32) -> bool {
        self.raises != mark || SIZING_RAISED.with(|r| r.replace(false))
    }
    pub fn rv(&self) -> i32 {
        if self.error {
            3
        } else if self.warn {
            1
        } else {
            0
        }
    }
}
impl Drop for HtmlDiag {
    fn drop(&mut self) {
        if !self.loud {
            QUIET_PASSES.with(|q| q.set(q.get() - 1));
        }
    }
}
thread_local! {
static QUIET_PASSES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
thread_local! { static SIZING_RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn sizing_warn(text: &str) {
    SIZING_RAISED.with(|r| r.set(true));
    if QUIET_PASSES.with(|q| q.get()) == 0 {
        crate::common::warn_stderr(text);
    }
}
pub fn find_charset(graph: &crate::cgraph::model::Graph) -> crate::cgraph::model::Charset {
    use crate::cgraph::model::{AttrCat, Charset};
    let p = match graph.attr(&[], AttrCat::Graph, "charset") {
        None => return Charset::Utf8,
        Some(p) if p.is_empty() => return Charset::Utf8,
        Some(p) => p,
    };
    if p.eq_ignore_ascii_case("latin-1")
        || p.eq_ignore_ascii_case("latin1")
        || p.eq_ignore_ascii_case("l1")
        || p.eq_ignore_ascii_case("ISO-8859-1")
        || p.eq_ignore_ascii_case("ISO_8859-1")
        || p.eq_ignore_ascii_case("ISO8859-1")
        || p.eq_ignore_ascii_case("ISO-IR-100")
    {
        Charset::Latin1
    } else if p.eq_ignore_ascii_case("big-5") || p.eq_ignore_ascii_case("big5") {
        Charset::Big5
    } else if p.eq_ignore_ascii_case("utf-8") || p.eq_ignore_ascii_case("utf8") {
        Charset::Utf8
    } else {
        crate::common::warn_stderr(&format!("Unsupported charset \"{p}\" - assuming utf-8\n"));
        Charset::Utf8
    }
}
pub fn charset_is_latin1(graph: &crate::cgraph::model::Graph) -> bool {
    graph.layout.charset == crate::cgraph::model::Charset::Latin1
}
pub fn charset_to_str(graph: &crate::cgraph::model::Graph) -> &'static str {
    graph.layout.charset.to_str()
}
pub fn parse(text: &str, charset: &'static str, diag: &mut HtmlDiag) -> Option<Label> {
    let mut p = Parser::default();
    let mut lx = Lexer::new(text, charset, diag);
    let out = parse_html(&mut p, &mut lx);
    if out.is_none() && !lx.errored() {
        lx.grammar_error("syntax error");
    }
    out
}
fn parse_html(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<Label> {
    if !matches!(lx.next(), Ok(Tok::Html)) {
        return None;
    }
    let label = match Head::of(lx.peek().ok()?) {
        Head::Table => parse_fonttable(p, lx)?,
        Head::Wrapper => match lx.peek_past_wrapper().ok()? {
            Head::Table => parse_fonttable(p, lx)?,
            _ => match parse_text(p, lx)? {
                TextEnd::Closed(txt) => Label::Txt(Box::new(txt)),
                TextEnd::AtTable => parse_fonttable(p, lx)?,
                TextEnd::AtClose => return None,
            },
        },
        _ => match parse_text(p, lx)? {
            TextEnd::Closed(txt) => Label::Txt(Box::new(txt)),
            TextEnd::AtTable => parse_fonttable(p, lx)?,
            TextEnd::AtClose => return None,
        },
    };
    match lx.next() {
        Ok(Tok::EndHtml) => {}
        _ => return None,
    }
    match lx.next() {
        Ok(Tok::Eof) => {}
        _ => return None,
    }
    Some(label)
}
enum TextEnd {
    Closed(Txt),
    AtClose,
    AtTable,
}
fn parse_fonttable(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<Label> {
    match Head::of(lx.peek().ok()?) {
        Head::Table => {
            let (data, cellborder, hrule, vrule) = enter_table(p, lx)?;
            Some(Label::Tbl(Box::new(parse_table(
                p, lx, data, cellborder, hrule, vrule,
            )?)))
        }
        Head::Wrapper => {
            let tok = lx.next().ok()?;
            p.push_font_tok(tok);
            let inner = match Head::of(lx.peek().ok()?) {
                Head::Table => {
                    let (data, cellborder, hrule, vrule) = enter_table(p, lx)?;
                    Label::Tbl(Box::new(parse_table(
                        p, lx, data, cellborder, hrule, vrule,
                    )?))
                }
                _ => return None,
            };
            p.fontstack.pop();
            match lx.next() {
                Ok(Tok::EndFont) => Some(inner),
                _ => None,
            }
        }
        _ => None,
    }
}
fn enter_table(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<(Data, Option<i8>, bool, bool)> {
    let (data, cellborder, hrule, vrule) = match lx.next() {
        Ok(Tok::Table(data, cellborder, hrule, vrule)) => (data, cellborder, hrule, vrule),
        _ => return None,
    };
    let pending = p.take_items_text();
    if non_space(&pending) {
        lx.grammar_error("Syntax error: non-space string used before <TABLE>");
        return None;
    }
    Some((data, cellborder, hrule, vrule))
}
fn parse_text(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<TextEnd> {
    match Head::of(lx.peek().ok()?) {
        Head::Text | Head::Br | Head::Wrapper | Head::StyleText => {}
        _ => return None,
    }
    loop {
        match Head::of(lx.peek().ok()?) {
            Head::Text => {
                let Tok::Text(s) = lx.next().ok()? else {
                    return None;
                };
                p.append_item(s);
            }
            Head::Br => {
                let Tok::Br(just) = lx.next().ok()? else {
                    return None;
                };
                p.append_line(just);
            }
            Head::Wrapper | Head::StyleText => {
                let tok = lx.next().ok()?;
                let before = p.item_count();
                p.push_font_tok(tok);
                match parse_text(p, lx)? {
                    TextEnd::AtClose => {}
                    TextEnd::AtTable => return Some(TextEnd::AtTable),
                    closed => return Some(closed),
                }
                p.fontstack.pop();
                if p.item_count() == before {
                    return None;
                }
                match lx.next() {
                    Ok(Tok::EndFont) => {}
                    _ => return None,
                }
            }
            Head::EndFont => return Some(TextEnd::AtClose),
            Head::Stop => {
                return Some(TextEnd::Closed(p.finish_text_txt()));
            }
            Head::Table => {
                return Some(TextEnd::AtTable);
            }
            _ => return None,
        }
    }
}
fn parse_table(
    p: &mut Parser,
    lx: &mut Lexer<'_>,
    data: Data,
    cellborder: Option<i8>,
    hrule: bool,
    vrule: bool,
) -> Option<Tbl> {
    let mut tbl = Tbl {
        data,
        cellborder: cellborder.unwrap_or(-1),
        hrule,
        vrule,
        ..Tbl::default()
    };
    let mut row: Vec<Cell> = Vec::new();
    let mut row_index = 0u16;
    let mut have_row = false;
    let mut occupied = std::collections::BTreeSet::new();
    let mut ruled_rows = std::collections::BTreeSet::new();
    let mut after_hr = false;
    loop {
        match lx.next() {
            Ok(Tok::Row) => {
                after_hr = false;
                if have_row {
                    finish_row(&mut tbl, &mut occupied, std::mem::take(&mut row), row_index);
                    row_index += 1;
                }
                if tbl.hrule {
                    ruled_rows.insert(row_index + 1);
                }
                have_row = true;
                parse_cells(p, lx, &mut row, tbl.vrule)?;
                match lx.next() {
                    Ok(Tok::EndRow) => {}
                    _ => return None,
                }
            }
            Ok(Tok::Hr) => {
                if !have_row || after_hr {
                    return None;
                }
                ruled_rows.insert(row_index + 1);
                after_hr = true;
            }
            Ok(Tok::HrStart) => {
                if !have_row || after_hr {
                    return None;
                }
                match lx.next() {
                    Ok(Tok::EndHr) => {
                        ruled_rows.insert(row_index + 1);
                        after_hr = true;
                    }
                    _ => return None,
                }
            }
            Ok(Tok::EndTable) => {
                if after_hr || !have_row {
                    return None;
                }
                if have_row {
                    finish_row(&mut tbl, &mut occupied, std::mem::take(&mut row), row_index);
                }
                break;
            }
            _ => return None,
        }
    }
    let mut pending = String::new();
    loop {
        match Head::of(lx.peek().ok()?) {
            Head::Text => {
                let Tok::Text(s) = lx.next().ok()? else {
                    return None;
                };
                pending.push_str(&s);
            }
            _ => break,
        }
    }
    if non_space(&pending) {
        lx.grammar_error("Syntax error: non-space string used after </TABLE>");
        return None;
    }
    for cell in &mut tbl.cells {
        if ruled_rows.contains(&(cell.row + cell.rowspan)) {
            cell.hruled = true;
        }
    }
    Some(tbl)
}
fn parse_cells(
    p: &mut Parser,
    lx: &mut Lexer<'_>,
    row: &mut Vec<Cell>,
    vrule_all: bool,
) -> Option<()> {
    let mut after_vr = false;
    let mut have_cell = false;
    loop {
        match Head::of(lx.peek().ok()?) {
            Head::Cell => {
                let Tok::Cell(data, colspan, rowspan) = lx.next().ok()? else {
                    return None;
                };
                after_vr = false;
                have_cell = true;
                let child = parse_cell_body(p, lx)?;
                match lx.next() {
                    Ok(Tok::EndCell) => {}
                    _ => return None,
                }
                let (hruled, vruled) = (false, vrule_all);
                row.push(Cell {
                    data,
                    colspan,
                    rowspan,
                    col: 0,
                    row: 0,
                    child,
                    hruled,
                    vruled,
                });
            }
            Head::Vr | Head::VrStart => {
                if !have_cell || after_vr {
                    return None;
                }
                let vr = match Head::of(lx.peek().ok()?) {
                    Head::Vr => {
                        lx.next().ok()?;
                        true
                    }
                    Head::VrStart => {
                        lx.next().ok()?;
                        matches!(lx.next(), Ok(Tok::EndVr))
                    }
                    _ => false,
                };
                if !vr {
                    return None;
                }
                if let Some(last) = row.last_mut() {
                    last.vruled = true;
                }
                after_vr = true;
            }
            Head::EndRow => {
                return if after_vr || !have_cell {
                    None
                } else {
                    Some(())
                };
            }
            _ => return None,
        }
    }
}
fn parse_cell_body(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<Label> {
    match Head::of(lx.peek().ok()?) {
        Head::Table => parse_fonttable(p, lx),
        Head::Wrapper => match lx.peek_past_wrapper().ok()? {
            Head::Table => parse_fonttable(p, lx),
            _ => match parse_text(p, lx)? {
                TextEnd::Closed(txt) => Some(Label::Txt(Box::new(txt))),
                TextEnd::AtTable => parse_fonttable(p, lx),
                TextEnd::AtClose => None,
            },
        },
        Head::Img => parse_image(lx, false),
        Head::Text => match lx.probe_image_after_text() {
            Ok(true) => parse_image(lx, true),
            Ok(false) => match parse_text(p, lx)? {
                TextEnd::Closed(txt) => Some(Label::Txt(Box::new(txt))),
                TextEnd::AtTable => parse_fonttable(p, lx),
                TextEnd::AtClose => None,
            },
            Err(_) => None,
        },
        Head::Br => match parse_text(p, lx)? {
            TextEnd::Closed(txt) => Some(Label::Txt(Box::new(txt))),
            TextEnd::AtTable => parse_fonttable(p, lx),
            TextEnd::AtClose => None,
        },
        Head::Stop => Some(Label::Txt(Box::new(p.finish_text_txt()))),
        _ => None,
    }
}
fn parse_image(lx: &mut Lexer<'_>, leading: bool) -> Option<Label> {
    if leading {
        loop {
            let is_text = matches!(lx.peek(), Ok(Tok::Text(_)));
            if !is_text {
                break;
            }
            let Tok::Text(s) = lx.next().ok()? else {
                return None;
            };
            if non_space(&s) {
                lx.grammar_error("Syntax error: non-space string used before <IMG>");
                return None;
            }
        }
    }
    let img = match lx.next() {
        Ok(Tok::Img(img)) => img,
        Ok(Tok::ImgStart(img)) => match lx.next() {
            Ok(Tok::EndImg) => img,
            _ => return None,
        },
        _ => return None,
    };
    loop {
        let is_text = matches!(lx.peek(), Ok(Tok::Text(_)));
        if !is_text {
            break;
        }
        let Tok::Text(s) = lx.next().ok()? else {
            return None;
        };
        if non_space(&s) {
            lx.grammar_error("Syntax error: non-space string used after <IMG>");
            return None;
        }
    }
    Some(Label::Img(Box::new(img)))
}
pub fn size_image_cell(img: &mut Image, env: &Env<'_>) -> Pt {
    let src = img.src.as_deref().unwrap_or("");
    if src.is_empty() {
        crate::common::err_stderr(&format!(
            "No or improper image file=\"{}\"\n",
            if img.src.is_none() { "(null)" } else { "" }
        ));
        return (0.0, 0.0);
    }
    let ((w, h), kind, warnings) =
        crate::common::usershape::gvusershape_size_with_warnings(env.graph, Some(src));
    for warning in warnings {
        crate::common::warn_stderr(&warning);
    }
    if w == -1.0 && h == -1.0 {
        crate::common::err_stderr(&format!("No or improper image file=\"{src}\"\n"));
        return (0.0, 0.0);
    }
    img.effective_scale = img
        .scale
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("false")
        .to_string();
    img.kind = kind;
    img.w = w;
    img.h = h;
    img.b = ((0.0, 0.0), (w, h));
    (w, h)
}
fn find_col(
    ps: &std::collections::BTreeSet<(u16, u16)>,
    row: u16,
    mut col: u16,
    colspan: u16,
) -> u16 {
    loop {
        let lastc = col + colspan - 1;
        let mut conflict = None;
        for c in (col..=lastc).rev() {
            if ps.contains(&(c, row)) {
                conflict = Some(c);
                break;
            }
        }
        match conflict {
            Some(c) => col = c + 1,
            None => return col,
        }
    }
}
fn finish_row(
    tbl: &mut Tbl,
    ps: &mut std::collections::BTreeSet<(u16, u16)>,
    mut row: Vec<Cell>,
    r: u16,
) {
    let mut c = 0u16;
    for cell in &mut row {
        cell.row = r;
        cell.col = find_col(ps, r, c, cell.colspan);
        for j in cell.col..cell.col + cell.colspan {
            for i in r..r + cell.rowspan {
                ps.insert((j, i));
            }
        }
        c = cell.col + cell.colspan;
        tbl.column_count = tbl.column_count.max(c as usize);
        tbl.row_count = tbl.row_count.max(r as usize + cell.rowspan as usize);
    }
    tbl.cells.append(&mut row);
}
#[derive(Clone)]
enum Tok {
    Html,
    EndHtml,
    Text(String),
    BrStart(u8),
    BrEnd,
    Br(u8),
    Font(FontSpec),
    EndFont,
    Style(StyleTag),
    Table(Data, Option<i8>, bool, bool),
    EndTable,
    Row,
    EndRow,
    Cell(Data, u16, u16),
    EndCell,
    Hr,
    HrStart,
    EndHr,
    Vr,
    VrStart,
    EndVr,
    Img(Image),
    ImgStart(Image),
    EndImg,
    Eof,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum StyleTag {
    Bold,
    Italic,
    Underline,
    Overline,
    Strike,
    Sup,
    Sub,
}
const BOLD: StyleTag = StyleTag::Bold;
const ITALIC: StyleTag = StyleTag::Italic;
const UNDERLINE: StyleTag = StyleTag::Underline;
const OVERLINE: StyleTag = StyleTag::Overline;
const STRIKE: StyleTag = StyleTag::Strike;
const SUP: StyleTag = StyleTag::Sup;
const SUB: StyleTag = StyleTag::Sub;
struct Fail;
type P<T> = Result<T, Fail>;
#[derive(Clone)]
enum Unit {
    Src(usize, usize),
    Syn(&'static str),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    Table,
    Wrapper,
    StyleText,
    Img,
    Text,
    Br,
    Cell,
    Vr,
    VrStart,
    EndRow,
    EndFont,
    Stop,
    Other,
}
impl Head {
    fn of(t: &Tok) -> Head {
        match t {
            Tok::Table(..) => Head::Table,
            Tok::Font(_) | Tok::Style(BOLD | ITALIC | UNDERLINE | OVERLINE) => Head::Wrapper,
            Tok::Style(STRIKE | SUP | SUB) => Head::StyleText,
            Tok::Img(_) => Head::Img,
            Tok::Text(_) => Head::Text,
            Tok::Br(_) => Head::Br,
            Tok::Cell(..) => Head::Cell,
            Tok::Vr => Head::Vr,
            Tok::VrStart => Head::VrStart,
            Tok::EndRow => Head::EndRow,
            Tok::EndFont => Head::EndFont,
            Tok::EndCell | Tok::EndHtml | Tok::Eof => Head::Stop,
            _ => Head::Other,
        }
    }
}
struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    mode: u8,
    open: Vec<String>,
    in_cell: bool,
    prevtok: Unit,
    currtok: Unit,
    diag: &'a mut HtmlDiag,
    back: std::collections::VecDeque<Tok>,
    charset: &'static str,
    utf8_pending: Vec<u8>,
}
impl<'a> Lexer<'a> {
    fn new(s: &'a str, charset: &'static str, diag: &'a mut HtmlDiag) -> Self {
        Lexer {
            s: s.as_bytes(),
            i: 0,
            mode: 0,
            open: vec!["HTML".to_string()],
            in_cell: true,
            prevtok: Unit::Syn(""),
            currtok: Unit::Syn(""),
            diag,
            back: std::collections::VecDeque::new(),
            charset,
            utf8_pending: Vec::new(),
        }
    }
    fn next(&mut self) -> P<Tok> {
        match self.back.pop_front() {
            Some(t) => Ok(t),
            None => self.produce(),
        }
    }
    fn peek(&mut self) -> P<&Tok> {
        if self.back.is_empty() {
            let t = self.produce()?;
            self.back.push_back(t);
        }
        Ok(self.back.front().expect("just pushed"))
    }
    fn peek_past_wrapper(&mut self) -> P<Head> {
        let first = Head::of(self.peek()?);
        if first != Head::Wrapper {
            return Ok(first);
        }
        let wrapped = self.back.pop_front().expect("cached by peek");
        let second = Head::of(self.peek()?);
        self.back.push_front(wrapped);
        Ok(second)
    }
    fn probe_image_after_text(&mut self) -> P<bool> {
        let mut popped: Vec<Tok> = Vec::new();
        let result = loop {
            let is_text = matches!(self.peek()?, Tok::Text(_));
            if is_text {
                popped.push(self.next()?);
                continue;
            }
            break matches!(self.peek()?, Tok::Img(_) | Tok::ImgStart(_));
        };
        for tok in popped.into_iter().rev() {
            self.back.push_front(tok);
        }
        Ok(result)
    }
    fn line_at(&self, pos: usize) -> usize {
        1 + self.s[..pos].iter().filter(|&&c| c == b'\n').count()
    }
    fn line(&self) -> usize {
        self.line_at(self.i)
    }
    fn context(&self) -> String {
        let span_bytes = |sp: &Unit| -> Vec<u8> {
            match sp {
                Unit::Src(a, b) => self.s[*a..*b].to_vec(),
                Unit::Syn(t) => t.as_bytes().to_vec(),
            }
        };
        let mut out = span_bytes(&self.prevtok);
        out.extend(span_bytes(&self.currtok));
        String::from_utf8_lossy(&out).into_owned()
    }
    fn grammar_error(&mut self, msg: &str) {
        let text = format!("{} in line {} \n", msg, self.line());
        self.diag.error(&text);
        let ctx = format!("... {} ...\n", self.context());
        self.diag.prev(&ctx);
    }
    fn xml_error(&mut self, msg: &str) {
        let text = format!("{} in line {} \n", msg, self.line());
        self.diag.error(&text);
        let ctx = format!("... {} ...\n", self.context());
        self.diag.prev(&ctx);
    }
    fn lex_error_at(&mut self, name: &str, line: usize) {
        self.diag.error = true;
        let text = format!("Unknown HTML element <{}> on line {} \n", name, line);
        self.diag.raw_error(&text);
    }
    fn produce(&mut self) -> P<Tok> {
        loop {
            let (span, direct): (Unit, Option<Tok>) = match self.mode {
                0 => {
                    self.mode = 1;
                    if self.charset == "BIG-5" {
                        self.prevtok = std::mem::replace(&mut self.currtok, Unit::Syn("<HTML>"));
                        self.xml_error("unknown encoding");
                        return Err(Fail);
                    }
                    (Unit::Syn("<HTML>"), Some(Tok::Html))
                }
                1 => {
                    if self.i >= self.s.len() {
                        self.mode = 2;
                        (Unit::Syn("</HTML>"), Some(Tok::EndHtml))
                    } else {
                        let start = self.i;
                        let end = self.find_next();
                        (Unit::Src(start, end), None)
                    }
                }
                _ => return Ok(Tok::Eof),
            };
            if let Unit::Src(_, e) = span {
                self.i = e;
            }
            self.prevtok = std::mem::replace(&mut self.currtok, span.clone());
            if self.mode == 2 {
                if !self.utf8_pending.is_empty() {
                    self.utf8_pending.clear();
                    self.xml_error("not well-formed (invalid token)");
                    return Err(Fail);
                }
                match self.open.len() {
                    0 => {
                        self.xml_error("not well-formed (invalid token)");
                        return Err(Fail);
                    }
                    1 => {}
                    _ => {
                        self.xml_error("mismatched tag");
                        return Err(Fail);
                    }
                }
                self.open.pop();
            }
            if let Some(t) = direct {
                return Ok(t);
            }
            if let Some(t) = self.feed(&span)? {
                return Ok(t);
            }
        }
    }
    fn find_next(&mut self) -> usize {
        let mut t = self.i + 1;
        if self.s[self.i] == b'<' {
            if self.s[t..].starts_with(b"!--") {
                t = self.eat_comment(t + 3);
            } else {
                while t < self.s.len() && self.s[t] != b'>' {
                    t += 1;
                }
            }
            if t >= self.s.len() {
                self.diag.warn("Label closed before end of HTML element\n");
                self.s.len()
            } else {
                t + 1
            }
        } else {
            while t < self.s.len() && self.s[t] != b'<' {
                if self.s[t] == b'&' && self.s.get(t + 1) != Some(&b'#') {
                    t = self.scan_entity(t + 1);
                } else {
                    t += 1;
                }
            }
            t
        }
    }
    fn eat_comment(&mut self, mut t: usize) -> usize {
        let mut depth = 1usize;
        let s = t;
        while depth > 0 && t < self.s.len() {
            let c = self.s[t];
            t += 1;
            if c == b'<' {
                depth += 1;
            } else if c == b'>' {
                depth -= 1;
            }
        }
        if t < self.s.len() {
            let ok = t >= 3 && &self.s[t - 3..t - 1] == b"--";
            if !ok {
                self.diag.warn("Unclosed comment\n");
            }
            let _ = s;
        }
        t
    }
    fn scan_entity(&self, t: usize) -> usize {
        let Some(semi) = self.s[t..].iter().position(|&c| c == b';').map(|p| t + p) else {
            return t;
        };
        let size = semi - t;
        if size > 8 || size < 2 {
            return t;
        }
        if let Some(v) = super::text::entity_value(&self.s[t..semi]) {
            let _ = v;
            return semi + 1;
        }
        t
    }
    fn feed(&mut self, span: &Unit) -> P<Option<Tok>> {
        let (start, end) = match span {
            Unit::Src(a, b) => (*a, *b),
            Unit::Syn(_) => {
                return Ok(None);
            }
        };
        if self.s[start] == b'<' {
            if self.s[start..].starts_with(b"<!--") {
                return Ok(None);
            }
            self.feed_tag(start, end)
        } else {
            self.feed_text(start, end)
        }
    }
    fn feed_text(&mut self, start: usize, end: usize) -> P<Option<Tok>> {
        let fed = self.text_unit_bytes(start, end);
        self.validate_char_data(&fed)?;
        if !self.in_cell {
            return Ok(None);
        }
        let fed = if self.charset == "ISO-8859-1" {
            super::text::expat_latin1_to_utf8(&fed)
        } else {
            fed
        };
        let kept: Vec<u8> = fed.iter().copied().filter(|&c| c >= b' ').collect();
        if kept.is_empty() {
            return Ok(None);
        }
        let text = decode_entities(&String::from_utf8_lossy(&kept));
        Ok(Some(Tok::Text(text)))
    }
    fn text_unit_bytes(&self, start: usize, end: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(end - start);
        let mut t = start;
        while t < end {
            let c = self.s[t];
            if c == b'&' && self.s.get(t + 1) != Some(&b'#') {
                let after = t + 1;
                if let Some(semi) = self.s[after..end]
                    .iter()
                    .position(|&b| b == b';')
                    .map(|p| after + p)
                {
                    let size = semi - after;
                    if (2..=8).contains(&size)
                        && let Some(v) = super::text::entity_value(&self.s[after..semi])
                    {
                        let _ = std::io::Write::write_fmt(&mut out, format_args!("&#{v};"));
                        t = semi + 1;
                        continue;
                    }
                }
                out.push(b'&');
                t += 1;
            } else {
                out.push(c);
                t += 1;
            }
        }
        out
    }
    fn feed_tag(&mut self, start: usize, end: usize) -> P<Option<Tok>> {
        let b = &self.s[start..end];
        self.validate_characters(b)?;
        let mut j = 1usize;
        let end_tag = b.get(j) == Some(&b'/');
        if end_tag {
            j += 1;
        }
        let name_start = j;
        if !b
            .get(j)
            .is_some_and(|&c| c.is_ascii_alphabetic() || c == b'_' || c == b':')
        {
            return Err(self.xml_fail("not well-formed (invalid token)"));
        }
        j += 1;
        while j < b.len()
            && (b[j].is_ascii_alphanumeric()
                || matches!(b[j], b'_' | b'.' | b':' | b'-')
                || b[j] >= 0x80)
        {
            j += 1;
        }
        let name = String::from_utf8_lossy(&b[name_start..j]).into_owned();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            match b.get(j) {
                None => return Err(self.xml_fail("not well-formed (invalid token)")),
                Some(b'>') => break,
                Some(b'/') => {
                    self_closing = true;
                    j += 1;
                    match b.get(j) {
                        Some(b'>') => break,
                        _ => return Err(self.xml_fail("not well-formed (invalid token)")),
                    }
                }
                _ => {
                    let k0 = j;
                    if !b[j].is_ascii_alphabetic() && b[j] != b'_' && b[j] != b':' && b[j] < 0x80 {
                        return Err(self.xml_fail("not well-formed (invalid token)"));
                    }
                    while j < b.len()
                        && (b[j].is_ascii_alphanumeric()
                            || matches!(b[j], b'_' | b'.' | b':' | b'-')
                            || b[j] >= 0x80)
                    {
                        j += 1;
                    }
                    let key = String::from_utf8_lossy(&b[k0..j]).into_owned();
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let val = if b.get(j) == Some(&b'=') {
                        j += 1;
                        while j < b.len() && b[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        match b.get(j) {
                            Some(&q @ (b'"' | b'\'')) => {
                                j += 1;
                                let v0 = j;
                                while j < b.len() && b[j] != q {
                                    j += 1;
                                }
                                if j >= b.len() {
                                    return Err(self.xml_fail("not well-formed (invalid token)"));
                                }
                                let raw = b[v0..j].to_vec();
                                j += 1;
                                self.validate_attr_value(&raw)?;
                                let normalized: Vec<u8> = raw
                                    .iter()
                                    .map(|&c| if c == b'\n' || c == b'\t' { b' ' } else { c })
                                    .collect();
                                if self.charset == "ISO-8859-1" {
                                    super::text::expat_latin1_to_utf8(&normalized)
                                } else {
                                    normalized
                                }
                            }
                            _ => {
                                return Err(self.xml_fail("not well-formed (invalid token)"));
                            }
                        }
                    } else {
                        return Err(self.xml_fail("not well-formed (invalid token)"));
                    };
                    let val = String::from_utf8_lossy(&val).into_owned();
                    let val = decode_attr_entities(&val);
                    if attrs.iter().any(|(k, _)| *k == key) {
                        return Err(self.xml_fail("duplicate attribute"));
                    }
                    attrs.push((key, val));
                }
            }
        }
        if end_tag {
            let top = self.open.pop();
            if top.as_deref() != Some(name.as_str()) {
                if let Some(t) = top {
                    self.open.push(t);
                }
                return Err(self.xml_fail("mismatched tag"));
            }
            self.end_element(&name).map(Some)
        } else {
            if !Self::is_known_element_name(&name.to_ascii_lowercase()) {
                let start_line = self.line_at(start);
                let end_line = self.line();
                self.lex_error_at(&name, start_line);
                if self_closing {
                    self.lex_error_at(&name, end_line);
                }
                return Err(Fail);
            }
            self.open.push(name.clone());
            let tok = self.start_element(&name, &attrs)?;
            if self_closing {
                self.open.pop();
                let close = self.end_element(&name)?;
                if let Some(coalesced) = coalesce(&tok, &close) {
                    return Ok(Some(coalesced));
                }
                self.back.push_back(close);
                return Ok(Some(tok));
            }
            Ok(Some(tok))
        }
    }
    fn start_element(&mut self, name: &str, attrs: &[(String, String)]) -> P<Tok> {
        let tok = match name.to_ascii_lowercase().as_str() {
            "table" => {
                self.in_cell = false;
                let (data, cellborder, hrule, vrule) = table_attrs(attrs, self.diag);
                Tok::Table(data, cellborder, hrule, vrule)
            }
            "tr" | "th" => {
                self.in_cell = false;
                Tok::Row
            }
            "td" => {
                self.in_cell = true;
                let (data, colspan, rowspan) = cell_attrs(attrs, self.diag);
                Tok::Cell(data, colspan, rowspan)
            }
            "font" => Tok::Font(font_attrs(attrs, self.diag)),
            "b" => Tok::Style(StyleTag::Bold),
            "i" => Tok::Style(StyleTag::Italic),
            "u" => Tok::Style(StyleTag::Underline),
            "o" => Tok::Style(StyleTag::Overline),
            "s" => Tok::Style(StyleTag::Strike),
            "sup" => Tok::Style(StyleTag::Sup),
            "sub" => Tok::Style(StyleTag::Sub),
            "br" => Tok::BrStart(br_attrs(attrs, self.diag)),
            "hr" => Tok::HrStart,
            "vr" => Tok::VrStart,
            "img" => Tok::ImgStart(img_attrs(attrs, self.diag)),
            "html" => Tok::Html,
            _ => {
                self.lex_error_at(name, self.line());
                return Err(Fail);
            }
        };
        Ok(tok)
    }
    fn end_element(&mut self, name: &str) -> P<Tok> {
        let tok = match name.to_ascii_lowercase().as_str() {
            "table" => {
                self.in_cell = true;
                Tok::EndTable
            }
            "tr" | "th" => Tok::EndRow,
            "td" => {
                self.in_cell = false;
                Tok::EndCell
            }
            "font" | "b" | "i" | "u" | "o" | "s" | "sup" | "sub" => Tok::EndFont,
            "br" => Tok::BrEnd,
            "hr" => Tok::EndHr,
            "vr" => Tok::EndVr,
            "img" => Tok::EndImg,
            "html" => Tok::EndHtml,
            _ => {
                self.lex_error_at(name, self.line());
                return Err(Fail);
            }
        };
        Ok(tok)
    }
    fn is_known_element_name(lower: &str) -> bool {
        matches!(
            lower,
            "table"
                | "tr"
                | "th"
                | "td"
                | "font"
                | "b"
                | "i"
                | "u"
                | "o"
                | "s"
                | "sup"
                | "sub"
                | "br"
                | "hr"
                | "vr"
                | "img"
                | "html"
        )
    }
    fn xml_fail(&mut self, msg: &str) -> Fail {
        self.xml_error(msg);
        Fail
    }
    fn validate_char_data(&mut self, fed: &[u8]) -> P<()> {
        let mut i = 0usize;
        while i < fed.len() {
            if fed[i] == b'&' {
                self.validate_entity(fed, i)?;
                while i < fed.len() && fed[i] != b';' && fed[i] != b'&' {
                    i += 1;
                }
            }
            i += 1;
        }
        self.validate_characters(fed)?;
        Ok(())
    }
    fn validate_entity(&mut self, fed: &[u8], i: usize) -> P<()> {
        let rest = &fed[i + 1..];
        if rest.first() == Some(&b'#') {
            let hex = matches!(rest.get(1), Some(b'x') | Some(b'X'));
            let mut j = if hex { 2 } else { 1 };
            let d0 = j;
            while j < rest.len()
                && (if hex {
                    rest[j].is_ascii_hexdigit()
                } else {
                    rest[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if j == d0 || rest.get(j) != Some(&b';') {
                return Err(self.xml_fail("not well-formed (invalid token)"));
            }
            let text = std::str::from_utf8(&rest[d0..j]).unwrap_or("");
            let v = if hex {
                u32::from_str_radix(text, 16).ok()
            } else {
                text.parse::<u32>().ok()
            };
            let ok = matches!(v, Some(c) if is_xml_char(c));
            return if ok {
                Ok(())
            } else {
                Err(self.xml_fail("reference to invalid character number"))
            };
        }
        let mut j = 0usize;
        while j < rest.len()
            && (rest[j].is_ascii_alphanumeric()
                || rest[j] == b'_'
                || rest[j] == b'.'
                || rest[j] == b'-')
        {
            j += 1;
        }
        if rest.get(j) != Some(&b';') || j == 0 {
            return Err(self.xml_fail("not well-formed (invalid token)"));
        }
        const XML_FIVE: [&str; 5] = ["amp", "lt", "gt", "quot", "apos"];
        let name = std::str::from_utf8(&rest[..j]).unwrap_or("");
        if !XML_FIVE.contains(&name) {
            return Err(self.xml_fail("undefined entity"));
        }
        Ok(())
    }
    fn expat_bytes(fed: &[u8]) -> Option<Vec<u8>> {
        let s = std::str::from_utf8(fed).ok()?;
        s.chars().map(|c| u8::try_from(c as u32).ok()).collect()
    }
    fn validate_characters(&mut self, fed: &[u8]) -> P<()> {
        if !utf8_parser(self.graph_charset()) {
            return Ok(());
        }
        let Some(raw) = Self::expat_bytes(fed) else {
            return Err(self.xml_fail("not well-formed (invalid token)"));
        };
        let mut buf = std::mem::take(&mut self.utf8_pending);
        buf.extend_from_slice(&raw);
        match std::str::from_utf8(&buf) {
            Ok(_) => Ok(()),
            Err(e) if e.error_len().is_none() => {
                self.utf8_pending = buf[e.valid_up_to()..].to_vec();
                Ok(())
            }
            Err(_) => Err(self.xml_fail("not well-formed (invalid token)")),
        }
    }
    fn validate_attr_value(&mut self, raw: &[u8]) -> P<()> {
        let mut i = 0usize;
        while i < raw.len() {
            match raw[i] {
                b'<' => return Err(self.xml_fail("not well-formed (invalid token)")),
                b'&' => self.validate_entity(raw, i)?,
                _ => {}
            }
            i += 1;
        }
        if utf8_parser(self.graph_charset()) {
            match Self::expat_bytes(raw) {
                Some(bytes) if std::str::from_utf8(&bytes).is_ok() => {}
                _ => return Err(self.xml_fail("not well-formed (invalid token)")),
            }
        }
        Ok(())
    }
    fn graph_charset(&self) -> &'static str {
        self.charset
    }
    fn errored(&self) -> bool {
        self.diag.error
    }
}
fn coalesce(first: &Tok, second: &Tok) -> Option<Tok> {
    Some(match (first, second) {
        (Tok::BrStart(a), Tok::BrEnd) => Tok::Br(*a),
        (Tok::HrStart, Tok::EndHr) => Tok::Hr,
        (Tok::VrStart, Tok::EndVr) => Tok::Vr,
        (Tok::ImgStart(s), Tok::EndImg) => Tok::Img(s.clone()),
        _ => return None,
    })
}
fn is_xml_char(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD
| 0x10000..=0x10FFFF)
}
fn decode_attr_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let Some(semi) = tail.find(';') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let name = &tail[..semi];
        if let Some(num) = name.strip_prefix('#') {
            let v = match num.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => num.parse::<u32>().ok(),
            };
            if let Some(c) = v.and_then(char::from_u32) {
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    out.push(b as char);
                }
            }
        } else {
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => None,
            };
            if let Some(c) = c {
                out.push(c);
            }
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}
fn utf8_parser(charset: &str) -> bool {
    charset == "UTF-8"
}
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
                    push_utf8(&mut out, v);
                    i = j + 1;
                    continue;
                }
            }
        } else {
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
fn do_int(diag: &mut HtmlDiag, v: &str, name: &str, min: i64, max: i64) -> Option<i64> {
    match crate::common::strconv::c_strtol(v) {
        None => {
            diag.warn(&format!("Improper {name} value {v} - ignored"));
            None
        }
        Some(b) if b > max => {
            diag.warn(&format!("{name} value {v} > {max} - too large - ignored"));
            None
        }
        Some(b) if b < min => {
            diag.warn(&format!("{name} value {v} < {min} - too small - ignored"));
            None
        }
        Some(b) => Some(b),
    }
}
fn br_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> u8 {
    let mut align = UNSET_ALIGN;
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "align" => {
                if v.eq_ignore_ascii_case("RIGHT") {
                    align = b'r';
                } else if v.eq_ignore_ascii_case("LEFT") {
                    align = b'l';
                } else if v.eq_ignore_ascii_case("CENTER") {
                    align = b'n';
                } else {
                    diag.warn(&format!("Illegal value {v} for ALIGN - ignored\n"));
                }
            }
            _ => do_attrs_warn(diag, k, "<BR>"),
        }
    }
    align
}
fn font_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> FontSpec {
    let mut f = FontSpec {
        name: None,
        color: None,
        size: -1.0,
        flags: 0,
    };
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "color" => f.color = Some(v.clone()),
            "face" => f.name = Some(v.clone()),
            "point-size" => {
                if let Some(b) = do_int(diag, v, "POINT-SIZE", 0, 255) {
                    f.size = b as f64;
                }
            }
            _ => do_attrs_warn(diag, k, "<FONT>"),
        }
    }
    f
}
fn img_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> Image {
    let mut img = Image::default();
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "src" => img.src = Some(v.clone()),
            "scale" => img.scale = Some(v.clone()),
            _ => do_attrs_warn(diag, k, "<IMG>"),
        }
    }
    img
}
fn do_attrs_warn(diag: &mut HtmlDiag, name: &str, elem: &str) {
    diag.warn(&format!("Illegal attribute {name} in {elem} - ignored\n"));
}
fn table_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> (Data, Option<i8>, bool, bool) {
    let mut d = Data::default();
    let mut cellborder: Option<i8> = None;
    let mut hrule = false;
    let mut vrule = false;
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "align" => halign(&mut d, v, diag, ""),
            "bgcolor" => d.bgcolor = Some(v.clone()),
            "border" => {
                if let Some(b) = do_int(diag, v, "BORDER", 0, 255) {
                    d.border = b as u8;
                    d.flags |= BORDER_SET;
                }
            }
            "cellborder" => {
                cellborder = do_int(diag, v, "CELLBORDER", 0, 127).map(|b| b as i8);
            }
            "cellpadding" => {
                if let Some(b) = do_int(diag, v, "CELLPADDING", 0, 255) {
                    d.pad = b as u8;
                    d.flags |= PAD_SET;
                }
            }
            "cellspacing" => {
                if let Some(b) = do_int(diag, v, "CELLSPACING", -128, 127) {
                    d.space = b as u8;
                    d.flags |= SPACE_SET;
                }
            }
            "color" => d.pencolor = Some(v.clone()),
            "columns" => {
                if v.starts_with('*') {
                    vrule = true;
                } else {
                    diag.warn(&format!("Unknown value {v} for COLUMNS - ignored\n"));
                }
            }
            "fixedsize" => fixedsize(&mut d, v, diag),
            "gradientangle" => {
                if let Some(a) = do_int(diag, v, "GRADIENTANGLE", 0, 360) {
                    d.gradientangle = a as u16;
                }
            }
            "height" => {
                if let Some(h) = do_int(diag, v, "HEIGHT", 0, 65535) {
                    d.height = h as u16;
                }
            }
            "href" => d.href = Some(v.clone()),
            "id" => d.id = Some(v.clone()),
            "port" => d.port = Some(v.clone()),
            "rows" => {
                if v.starts_with('*') {
                    hrule = true;
                } else {
                    diag.warn(&format!("Unknown value {v} for ROWS - ignored\n"));
                }
            }
            "sides" => sides(&mut d, v, diag),
            "style" => style(&mut d, v, diag),
            "target" => d.target = Some(v.clone()),
            "title" | "tooltip" => d.title = Some(v.clone()),
            "valign" => valign(&mut d, v, diag),
            "width" => {
                if let Some(w) = do_int(diag, v, "WIDTH", 0, 65535) {
                    d.width = w as u16;
                }
            }
            _ => do_attrs_warn(diag, k, "<TABLE>"),
        }
    }
    (d, cellborder, hrule, vrule)
}
fn cell_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> (Data, u16, u16) {
    let mut d = Data::default();
    let (mut colspan, mut rowspan) = (1u16, 1u16);
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "align" => halign(&mut d, v, diag, " in TD"),
            "balign" => match v.to_ascii_uppercase().as_str() {
                "LEFT" => d.flags |= BALIGN_LEFT,
                "RIGHT" => d.flags |= BALIGN_RIGHT,
                "CENTER" => {}
                _ => diag.warn(&format!("Illegal value {v} for BALIGN in TD - ignored\n")),
            },
            "bgcolor" => d.bgcolor = Some(v.clone()),
            "border" => {
                if let Some(b) = do_int(diag, v, "BORDER", 0, 255) {
                    d.border = b as u8;
                    d.flags |= BORDER_SET;
                }
            }
            "cellpadding" => {
                if let Some(b) = do_int(diag, v, "CELLPADDING", 0, 255) {
                    d.pad = b as u8;
                    d.flags |= PAD_SET;
                }
            }
            "cellspacing" => {
                if let Some(b) = do_int(diag, v, "CELLSPACING", -128, 127) {
                    d.space = b as u8;
                    d.flags |= SPACE_SET;
                }
            }
            "color" => d.pencolor = Some(v.clone()),
            "colspan" => match do_int(diag, v, "COLSPAN", 0, 65535) {
                None => {}
                Some(0) => diag.warn("COLSPAN value cannot be 0 - ignored\n"),
                Some(n) => colspan = n as u16,
            },
            "fixedsize" => fixedsize(&mut d, v, diag),
            "gradientangle" => {
                if let Some(a) = do_int(diag, v, "GRADIENTANGLE", 0, 360) {
                    d.gradientangle = a as u16;
                }
            }
            "height" => {
                if let Some(h) = do_int(diag, v, "HEIGHT", 0, 65535) {
                    d.height = h as u16;
                }
            }
            "href" => d.href = Some(v.clone()),
            "id" => d.id = Some(v.clone()),
            "port" => d.port = Some(v.clone()),
            "rowspan" => match do_int(diag, v, "ROWSPAN", 0, 65535) {
                None => {}
                Some(0) => diag.warn("ROWSPAN value cannot be 0 - ignored\n"),
                Some(n) => rowspan = n as u16,
            },
            "sides" => sides(&mut d, v, diag),
            "style" => style(&mut d, v, diag),
            "target" => d.target = Some(v.clone()),
            "title" | "tooltip" => d.title = Some(v.clone()),
            "valign" => valign(&mut d, v, diag),
            "width" => {
                if let Some(w) = do_int(diag, v, "WIDTH", 0, 65535) {
                    d.width = w as u16;
                }
            }
            _ => do_attrs_warn(diag, k, "<TD>"),
        }
    }
    (d, colspan, rowspan)
}
fn halign(d: &mut Data, v: &str, diag: &mut HtmlDiag, suffix: &str) {
    let hit = match () {
        _ if v.eq_ignore_ascii_case("LEFT") => {
            d.flags |= HALIGN_LEFT;
            true
        }
        _ if v.eq_ignore_ascii_case("RIGHT") => {
            d.flags |= HALIGN_RIGHT;
            true
        }
        _ if v.eq_ignore_ascii_case("TEXT") && suffix == " in TD" => {
            d.flags |= HALIGN_TEXT;
            true
        }
        _ if v.eq_ignore_ascii_case("CENTER") => true,
        _ => false,
    };
    if !hit {
        if suffix == " in TD" {
            diag.warn(&format!("Illegal value {v} for ALIGN in TD - ignored\n"));
        } else {
            diag.warn(&format!("Illegal value {v} for ALIGN - ignored\n"));
        }
    }
}
fn valign(d: &mut Data, v: &str, diag: &mut HtmlDiag) {
    match v.to_ascii_uppercase().as_str() {
        "BOTTOM" => d.flags |= VALIGN_BOTTOM,
        "TOP" => d.flags |= VALIGN_TOP,
        "MIDDLE" => {}
        _ => diag.warn(&format!("Illegal value {v} for VALIGN - ignored\n")),
    }
}
fn fixedsize(d: &mut Data, v: &str, diag: &mut HtmlDiag) {
    if v.eq_ignore_ascii_case("TRUE") {
        d.flags |= FIXED_FLAG;
    } else if !v.eq_ignore_ascii_case("FALSE") {
        diag.warn(&format!("Illegal value {v} for FIXEDSIZE - ignored\n"));
    }
}
fn sides(d: &mut Data, v: &str, diag: &mut HtmlDiag) {
    let mut flags = 0u16;
    for c in v.bytes() {
        match c.to_ascii_lowercase() {
            b'l' => flags |= BORDER_LEFT,
            b't' => flags |= BORDER_TOP,
            b'r' => flags |= BORDER_RIGHT,
            b'b' => flags |= BORDER_BOTTOM,
            _ => {
                diag.raw_warn(&format!(
                    "Unrecognized character '{}' ({}) in sides attribute\n",
                    c as char, c
                ));
            }
        }
    }
    if flags != BORDER_MASK {
        d.flags |= flags;
    }
    d.sides = flags as u8;
}
fn style(d: &mut Data, v: &str, diag: &mut HtmlDiag) {
    for tk in v.split([' ', ',']).filter(|t| !t.is_empty()) {
        match tk.to_ascii_uppercase().as_str() {
            "ROUNDED" => d.style.rounded = true,
            "RADIAL" => d.style.radial = true,
            "SOLID" => {
                d.style.dotted = false;
                d.style.dashed = false;
            }
            "INVISIBLE" | "INVIS" => d.style.invisible = true,
            "DOTTED" => d.style.dotted = true,
            "DASHED" => d.style.dashed = true,
            _ => diag.warn(&format!("Illegal value {tk} for STYLE - ignored\n")),
        }
    }
}
#[derive(Clone)]
pub struct Env<'a> {
    pub size: f64,
    pub name: String,
    pub color: String,
    pub subst: SubstCtx,
    pub graph: &'a Graph,
}
#[derive(Clone, Default)]
pub struct SubstCtx {
    pub g_str: String,
    pub n_str: String,
    pub l_str: String,
    pub is_edge: bool,
    pub t_str: String,
    pub h_str: String,
    pub e_str: String,
}
impl SubstCtx {
    pub fn node(graph_name: &str, node_name: &str) -> Self {
        SubstCtx {
            g_str: graph_name.to_string(),
            n_str: node_name.to_string(),
            l_str: "\\L".to_string(),
            is_edge: false,
            t_str: "\\T".to_string(),
            h_str: "\\H".to_string(),
            e_str: "\\E".to_string(),
        }
    }
    pub fn graph(graph_name: &str) -> Self {
        SubstCtx {
            g_str: graph_name.to_string(),
            n_str: "\\N".to_string(),
            l_str: "\\L".to_string(),
            is_edge: false,
            t_str: "\\T".to_string(),
            h_str: "\\H".to_string(),
            e_str: "\\E".to_string(),
        }
    }
    pub fn edge(graph_name: &str, tail: &str, head: &str, directed: bool) -> Self {
        SubstCtx {
            g_str: graph_name.to_string(),
            n_str: "\\N".to_string(),
            l_str: "\\L".to_string(),
            is_edge: true,
            t_str: tail.to_string(),
            h_str: head.to_string(),
            e_str: if directed { "->" } else { "--" }.to_string(),
        }
    }
    pub fn with_l(mut self, l: &str) -> Self {
        self.l_str = l.to_string();
        self
    }
}
pub fn strdup_and_subst_obj(s: &str, ctx: &SubstCtx) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(&ctx.g_str),
                    'N' => out.push_str(&ctx.n_str),
                    'L' => out.push_str(&ctx.l_str),
                    'T' => out.push_str(&ctx.t_str),
                    'H' => out.push_str(&ctx.h_str),
                    'E' => {
                        if ctx.is_edge {
                            out.push_str(&ctx.t_str);
                            out.push_str(&ctx.e_str);
                            out.push_str(&ctx.h_str);
                        }
                    }
                    '\\' => out.push('\\'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
pub fn size_html_txt(txt: &mut Txt, env: &Env<'_>) {
    for span in &mut txt.spans {
        for item in &mut span.items {
            item.text = strdup_and_subst_obj(&item.text, &env.subst);
        }
    }
    let mut simple = true;
    let mut prev_fsize = -1.0f64;
    let mut prev_fname: Option<String> = None;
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
fn measure_item(item: &mut Item, env: &Env<'_>) -> (f64, f64, f64, f64, f64) {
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
            tf.name.clone_from(&env.name);
            tf.flags = 0;
        }
    }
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
pub fn size_html_tbl(tbl: &mut Tbl, env: &Env<'_>) {
    for i in 0..tbl.cells.len() {
        let pad = if tbl.cells[i].data.flags & PAD_SET == 0 {
            if tbl.data.flags & PAD_SET != 0 {
                tbl.data.pad
            } else {
                DEFAULT_CELLPADDING
            }
        } else {
            tbl.cells[i].data.pad
        };
        let border = if tbl.cells[i].data.flags & BORDER_SET == 0 {
            if tbl.cellborder >= 0 {
                tbl.cellborder as u8
            } else if tbl.data.flags & BORDER_SET != 0 {
                tbl.data.border
            } else {
                DEFAULT_BORDER
            }
        } else {
            tbl.cells[i].data.border
        };
        tbl.cells[i].data.pad = pad;
        tbl.cells[i].data.border = border;
        let child_sz = match &mut tbl.cells[i].child {
            Label::Img(img) => size_image_cell(img, env),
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
        let mut sz = (child_sz.0 + margin, child_sz.1 + margin);
        if tbl.cells[i].data.flags & FIXED_FLAG != 0 {
            if tbl.cells[i].data.width != 0 && tbl.cells[i].data.height != 0 {
                if (tbl.cells[i].data.width as f64) < sz.0
                    || (tbl.cells[i].data.height as f64) < sz.1
                {
                    if !matches!(tbl.cells[i].child, Label::Img(_)) {
                        sizing_warn("cell size too small for content\n");
                    }
                }
                sz = (0.0, 0.0);
            } else {
                sizing_warn("fixed cell size with unspecified width or height\n");
            }
        }
        tbl.cells[i].data.b.1 = (
            sz.0.max(tbl.cells[i].data.width as f64),
            sz.1.max(tbl.cells[i].data.height as f64),
        );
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
    if tbl.data.flags & FIXED_FLAG != 0 {
        if tbl.data.width != 0 && tbl.data.height != 0 {
            if ((tbl.data.width as f64) < wd) || ((tbl.data.height as f64) < ht) {
                sizing_warn("table size too small for content\n");
            }
            wd = 0.0;
            ht = 0.0;
        } else {
            sizing_warn("fixed table size with unspecified width or height\n");
        }
    }
    tbl.data.b.1 = (
        wd.max(tbl.data.width as f64),
        ht.max(tbl.data.height as f64),
    );
}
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
fn pos_html_txt(txt: &mut Txt, dflt: u8) {
    for span in &mut txt.spans {
        if span.just == UNSET_ALIGN {
            span.just = dflt;
        }
    }
}
pub fn pos_html_tbl(tbl: &mut Tbl, pos: (Pt, Pt), sides: u8, parent_pen: Option<&str>) {
    if let Some(parent) = parent_pen {
        if tbl.data.pencolor.is_none() {
            tbl.data.pencolor = Some(parent.to_string());
        }
    }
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
    let pen = tbl.data.pencolor.clone();
    for (i, (cbox, mask)) in boxes.into_iter().enumerate() {
        pos_html_cell(&mut tbl.cells[i], cbox, mask, pen.as_deref());
    }
    tbl.data.sides = sides;
    tbl.data.b = pos;
}
fn round_i(v: f64) -> i64 {
    v.round() as i64
}
fn pos_html_cell(cell: &mut Cell, pos: (Pt, Pt), sides: u8, parent_pen: Option<&str>) {
    if let Some(parent) = parent_pen {
        if cell.data.pencolor.is_none() {
            cell.data.pencolor = Some(parent.to_string());
        }
    }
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
        Label::Img(img) => {
            let oldsz = (img.b.1.0 - img.b.0.0, img.b.1.1 - img.b.0.1);
            let delx = cbox.1.0 - cbox.0.0 - oldsz.0;
            if delx > 0.0 {
                match cell.data.flags & HALIGN_MASK {
                    HALIGN_LEFT => cbox.1.0 -= delx,
                    HALIGN_RIGHT => cbox.0.0 += delx,
                    _ => {}
                }
            }
            let dely = cbox.1.1 - cbox.0.1 - oldsz.1;
            if dely > 0.0 {
                match cell.data.flags & VALIGN_MASK {
                    VALIGN_BOTTOM => cbox.1.1 -= dely,
                    VALIGN_TOP => cbox.0.1 += dely,
                    _ => {}
                }
            }
            img.b = cbox;
        }
        Label::Tbl(t) => {
            let pen = cell.data.pencolor.clone();
            pos_html_tbl(t, cbox, sides, pen.as_deref());
        }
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
pub fn get_pen_color<'a>(pencolor: Option<&'a str>, color: Option<&'a str>) -> Option<&'a str> {
    if pencolor.is_some_and(|s| !s.is_empty()) {
        pencolor
    } else if color.is_some_and(|s| !s.is_empty()) {
        color
    } else {
        None
    }
}
pub fn finish_txt_box(txt: &mut Txt) -> (f64, f64) {
    let wd2 = txt.b.1.0 / 2.0;
    let ht2 = txt.b.1.1 / 2.0;
    txt.b = ((-wd2, -ht2), (wd2, ht2));
    (txt.b.1.0 - txt.b.0.0, txt.b.1.1 - txt.b.0.1)
}
pub fn finish_tbl_box(tbl: &mut Tbl, pen: Option<&str>) -> (f64, f64) {
    if tbl.data.pencolor.is_none() {
        tbl.data.pencolor = pen.map(str::to_string);
    }
    let wd2 = tbl.data.b.1.0 / 2.0;
    let ht2 = tbl.data.b.1.1 / 2.0;
    let b = ((-wd2, -ht2), (wd2, ht2));
    pos_html_tbl(tbl, b, super::SIDE_ALL, None);
    (b.1.0 - b.0.0, b.1.1 - b.0.1)
}
pub fn has_port_id(tbl: &Tbl, id: &str) -> bool {
    let eq = |port: &Option<String>| port.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(id));
    if eq(&tbl.data.port) {
        return true;
    }
    tbl.cells.iter().any(|cell| {
        if eq(&cell.data.port) {
            return true;
        }
        match &cell.child {
            Label::Tbl(t) => has_port_id(t, id),
            Label::Txt(_) | Label::Img(_) => false,
        }
    })
}
fn port_to_tbl<'a>(tbl: &'a Tbl, id: &str) -> Option<&'a Data> {
    let eq = |port: &Option<String>| port.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(id));
    if eq(&tbl.data.port) {
        return Some(&tbl.data);
    }
    for cell in &tbl.cells {
        if eq(&cell.data.port) {
            return Some(&cell.data);
        }
        if let Label::Tbl(t) = &cell.child
            && let Some(d) = port_to_tbl(t, id)
        {
            return Some(d);
        }
    }
    None
}
pub fn html_port(tbl: &Tbl, portname: &str) -> Option<((Pt, Pt), u8)> {
    let d = port_to_tbl(tbl, portname)?;
    Some((d.b, d.sides))
}
