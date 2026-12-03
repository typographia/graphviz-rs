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
pub const BORDER_LEFT: u16 = 1 << 10;
pub const BORDER_TOP: u16 = 1 << 11;
pub const BORDER_RIGHT: u16 = 1 << 12;
pub const BORDER_BOTTOM: u16 = 1 << 13;
pub const BORDER_MASK: u16 = BORDER_LEFT | BORDER_TOP | BORDER_RIGHT | BORDER_BOTTOM;
/// C: `FIXED_FLAG` (htmltable.h:26) — a WIDTH/HEIGHT was given on the
/// table/cell (`htmllex.c:273`).
const FIXED_FLAG: u16 = 1;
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
    /// `GRADIENTANGLE` (htmllex.c:196-204) — parsed for the draw half's
    /// gradient work; `WIDTH`/`HEIGHT`-class bounds apply.
    pub gradientangle: u16,
    /// The map-only attributes (`href`/`target`/`title`/`id`): stored
    /// verbatim, consumed by the anchor emit half.
    pub href: Option<String>,
    pub target: Option<String>,
    pub title: Option<String>,
    pub id: Option<String>,
    /// `box`: `(LL, UR)`.
    pub b: (Pt, Pt),
}

/// C: `htmllabel_t`.
#[derive(Clone, Debug)]
pub enum Label {
    Tbl(Box<Tbl>),
    Txt(Box<Txt>),
    /// `HTML_IMAGE` — the cell-body `<IMG SRC=…>` (htmlparse.y:334).  `None`
    /// is no SRC attribute (C's NULL — the sizing error spells it `(null)`
    /// and the emit half's `assert(cp->src)` aborts); C sizes the image
    /// through the usershape cache (htmltable.c:592-624), which
    /// [`size_image_cell`] transcribes.
    Img(Option<String>),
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
    /// the table's `ROWS="*"` (htmllex.c:259-268): every row is ruled
    pub hrule: bool,
    /// the table's `COLUMNS="*"` (htmllex.c:248-257): every cell is vruled
    pub vrule: bool,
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
    /// The `<B>`-family push: `mkFont(ctx, 0, FLAG)` with inherited fields
    /// (htmllex.c:624-644) — the flag ORs onto the current entry.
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
    /// How many text items/lines exist — the `text`-needs-at-least-one-item
    /// check around a wrapper.
    fn item_count(&self) -> usize {
        self.items.len() + self.spans.len()
    }
    /// The text the parser accumulated since the last item boundary — C's
    /// `agxbuse(scanner->parser.str)` at the two `opt_space` actions.  The
    /// port keeps the pending run in `items` (each item is one text run).
    fn take_items_text(&mut self) -> String {
        let mut out = String::new();
        for item in std::mem::take(&mut self.items) {
            out.push_str(&item.text);
        }
        out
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

/// C: `nonSpace` (htmlparse.y:156-163) — only a literal space is skippable;
/// tab, newline and every non-ASCII byte count as content.
fn non_space(s: &str) -> bool {
    s.bytes().any(|c| c != b' ')
}

/// C's `parseHTML` contract (htmlparse.c:2019-2021 comment): the parsed
/// label, plus `*warn` = 0 success / 1 warning / 3 error.  The port splits
/// the value in two: `Option<Label>` and this flag record.
///
/// Every diagnostic prints at raise time, byte for byte — C's `agerr`
/// printer writes `Warning: `/`Error: ` + the formatted text immediately and
/// appends nothing (agerror.c:86-125), so messages whose format has no `\n`
/// glue onto the next message exactly as C's do.
pub struct HtmlDiag {
    /// C's `ctx->warn` (htmllex.c:752): raised by every `agwarningf` site.
    pub warn: bool,
    /// How many diagnostics this accumulator has raised.  C's `make_label`
    /// reads `make_html_label`'s return value per call; a shared accumulator
    /// (dotinit hands one to the main label and then the xlabel) needs the
    /// per-call delta, which the sticky `warn`/`error` flags cannot give.
    raises: u32,
    /// C's `ctx->error` (htmllex.c:753): raised by the first fatal site;
    /// `htmlerror`'s guard (htmllex.c:57-59) then silences later ones — the
    /// port fails fast at the first fatal site, which prints the same single
    /// message and leaves the same flags.
    pub error: bool,
    /// `false` mutes the printer for a *second* parse of the same label: the
    /// port sizes/derives html labels in two passes (geometry in the engine,
    /// drawing in the renderer) where C parses once, so the second pass must
    /// not repeat the bytes.
    pub loud: bool,
}

impl HtmlDiag {
    /// A fresh accumulator; `loud` decides whether diagnostics print.  A
    /// quiet accumulator also enters the quiet-pass count ([`QUIET_PASSES`])
    /// for its whole lifetime, so the sizing walk's prints — which carry no
    /// `HtmlDiag` in reach — stay silent in it.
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

    /// C `agwarningf`.
    fn warn(&mut self, text: &str) {
        self.warn = true;
        self.raises += 1;
        if self.loud {
            crate::common::warn_stderr(text);
        }
    }

    /// C `agerrorf` — the fatal sites (the first one wins).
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

    /// The unguarded print for `lexerror`'s doubled output.
    fn raw_error(&mut self, text: &str) {
        self.raises += 1;
        if self.loud {
            crate::common::err_stderr(text);
        }
    }

    /// The unflagging print — C's bare `agwarningf` whose handler returns 0,
    /// so `doAttrs`' `(ctx)->warn |= CALL_ACTION(...)` (htmllex.c:547) ORs in
    /// nothing: `sidesfn` (htmllex.c:115).  The channel prints, the warn
    /// flag does not rise (ORACLE: `SIDES="lx"` prints the warning alone, no
    /// `in label of` continuation).
    fn raw_warn(&mut self, text: &str) {
        self.raises += 1;
        if self.loud {
            crate::common::warn_stderr(text);
        }
    }

    /// C `agerr(AGPREV, …)` — the `in label of …` continuations.
    pub fn prev(&mut self, text: &str) {
        if self.loud {
            crate::common::prev_stderr(text);
        }
    }

    /// Whether any diagnostic fired — C's `rv != 0`, which is what makes
    /// `make_label` append the object continuation (labels.c:148-159).  This
    /// is C's single read of `make_html_label`'s return value, so it
    /// consumes the sizing walk's [`SIZING_RAISED`] bit on the way out.
    pub fn raised(&self) -> bool {
        self.error || self.warn || SIZING_RAISED.with(|r| r.replace(false))
    }

    /// `parseHTML`'s `*warn` value: 3 when an error fired, else 1 on any
    /// warning, else 0.
    /// A mark for [`Self::since`] - see `raises`.
    pub fn mark(&self) -> u32 {
        self.raises
    }

    /// Whether a diagnostic fired since `mark` - C's per-call read of
    /// `make_html_label`'s return value, which is what appends the object
    /// continuation (labels.c:148-159).  Consumes the sizing walk's bit the
    /// way [`Self::raised`] does.
    pub fn since(&self, mark: u32) -> bool {
        self.raises != mark || SIZING_RAISED.with(|r| r.replace(false))
    }

    /// `parseHTML`'s `*warn` value: 3 when an error fired, else 1 on any
    /// warning, else 0.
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

// How many quiet (`HtmlDiag::new(false)`) parse scopes are in flight.
// C parses each html label exactly once and its `agwarningf`s go straight to
// stderr; the port derives html labels in two passes (the engine's
// parse-of-record plus the render side's silent re-parse, see `rich`'s
// module doc), so the diagnostics that reach no `HtmlDiag` — the sizing
// walk's prints, which C emits from `size_html_tbl`/`size_html_cell`
// (htmltable.c:1171/:1177/:1712/:1718) — must not repeat in a quiet pass.
thread_local! {
    static QUIET_PASSES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
// C's sizing `rv` bit, raised by [`sizing_warn`]: `size_html_cell` and
// `size_html_tbl` return 1 past each sizing problem (htmltable.c:1169-1180,
// :1710-1721), `make_html_label` ORs the walk's return into its own rv
// (htmltable.c:1915), and `make_label` reads that once to append the
// `in label of …` continuation (labels.c:148).  [`HtmlDiag::raised`] is that
// single read.
thread_local! {
    static SIZING_RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The html sizing walk's `agwarningf` (htmltable.c:1171 `cell size too small
/// for content`, :1177 `fixed cell size with unspecified width or height`,
/// :1712 `table size too small for content`, :1718 `fixed table size with
/// unspecified width or height`): print through the ambient channel unless a
/// quiet re-parse is in flight ([`QUIET_PASSES`] — the parse-of-record
/// already printed these bytes), and raise C's `rv` bit for `make_label`'s
/// continuation gate ([`SIZING_RAISED`], read by [`HtmlDiag::raised`]).
fn sizing_warn(text: &str) {
    SIZING_RAISED.with(|r| r.set(true));
    if QUIET_PASSES.with(|q| q.get()) == 0 {
        crate::common::warn_stderr(text);
    }
}

/// C `findCharset` (input.c:552-573): the graph's `charset` attribute —
/// `late_nnstring(g, agfindgraphattr(g, "charset"), "utf-8")`, so an absent
/// **or empty** value is the UTF-8 default, silently — classified, with the
/// unsupported spellings warning here (input.c:568).  C runs this once per
/// graph at `graph_init` (input.c:624, from `gvLayoutJobs` for every
/// engine), i.e. before any label exists and whether or not the graph has an
/// html label; the port resolves it in `gvc::Job::layout` into
/// [`crate::cgraph::model::Layout::charset`], and every downstream read
/// ([`charset_to_str`]/[`charset_is_latin1`]) consumes that cache, so the
/// warning prints exactly once, in C's position.
pub fn find_charset(graph: &crate::cgraph::model::Graph) -> crate::cgraph::model::Charset {
    use crate::cgraph::model::{AttrCat, Charset};
    // late_nnstring (utils.c:96-101): NULL (never declared) and the empty
    // string both fall back to "utf-8" without a warning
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

/// C `GD_charset(g) == CHAR_LATIN1` — whether the cached classification
/// ([`crate::cgraph::model::Layout::charset`], resolved by [`find_charset`])
/// selects `latin1ToUTF8` over `htmlEntityUTF8` (labels.c:173-179).
pub fn charset_is_latin1(graph: &crate::cgraph::model::Graph) -> bool {
    graph.layout.charset == crate::cgraph::model::Charset::Latin1
}

/// C `charsetToStr(GD_charset(g))` (input.c:806-826) — the expat encoding
/// string for the cached classification.  No warning here: C's
/// unsupported-charset notice fired once at `findCharset` time
/// (input.c:568), which the port runs in `gvc::Job::layout`; this read sees
/// the normalized value.
pub fn charset_to_str(graph: &crate::cgraph::model::Graph) -> &'static str {
    graph.layout.charset.to_str()
}

/// C: `parseHTML` — parse the label body.  `None` on a fatal parse error:
/// C's rv==3 branch then keeps the label's **raw text** with `html = false`
/// and no spans (htmltable.c:1886-1890), the errors having been printed
/// here.  (Only a non-fatal parse-of-record failure reverts to the object's
/// name — htmltable.c:1901-1918 — which is the `rv != 3` arm of
/// [`finish_html_label`].)
pub fn parse(text: &str, charset: &'static str, diag: &mut HtmlDiag) -> Option<Label> {
    let mut p = Parser::default();
    let mut lx = Lexer::new(text, charset, diag);
    let out = parse_html(&mut p, &mut lx);
    if out.is_none() && !lx.errored() {
        // the grammar's only error production (htmlparse.y:208): C's
        // htmlerror prints when the failure was not a lexer/XML error
        lx.grammar_error("syntax error");
    }
    out
}

/// The grammar (htmlparse.y:205-350), transcribed production by production.
/// The reference build's generated tables are the acceptance oracle — one
/// bison-visible quirk is load-bearing: `HR := T_hr T_end_hr` and
/// `VR := T_vr T_end_vr` need their close as the **very next token**, so the
/// open `<HR>`/`<VR>` spellings are syntax errors everywhere except when
/// closed immediately (`<HR/>` reduces to the single `T_HR` token and is the
/// only spelling the between-positions accept in practice; probed).
///
/// Every failure is fatal (`html := error { cleanup; YYABORT; }`,
/// htmlparse.y:208): C prints exactly one diagnostic — whichever fires
/// first, in token order — and the label fails, so the port's fail-fast
/// `?`-propagation prints the same bytes.
///
/// The grammar (htmlparse.y:205-350), transcribed production by production.
/// The reference build's generated tables are the acceptance oracle — two
/// bison-visible behaviors are load-bearing and ORACLE-probed:
///
/// * the two `opt_space` actions run at *reduce* time, so the nonSpace
///   check's error context carries the token that triggered the reduction
///   (`x<TABLE>`, ` x</TD>`);
/// * `HR := T_hr T_end_hr` / `VR := T_vr T_end_vr` need their close as the
///   very next token, so the open `<HR>`/`<VR>` spellings are syntax errors
///   everywhere; only the coalesced `<HR/>` form is accepted in practice.
///
/// Every grammar failure is fatal (`html := error { cleanup; YYABORT; }`,
/// htmlparse.y:208): C prints exactly one diagnostic — whichever fires
/// first, in token order — so the port's fail-fast `?`-propagation prints
/// the same bytes.

/// `html : T_html fonttext T_end_html | T_html fonttable T_end_html`.
fn parse_html(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<Label> {
    // the lexer's mode-0 unit produced `T_html`; the grammar consumes it
    if !matches!(lx.next(), Ok(Tok::Html)) {
        return None; // unreachable: the artificial unit is always first
    }
    let label = match Head::of(lx.peek().ok()?) {
        // a lexer Err is C's `T_error` (htmllex.c:1042 — `htmllex` returns it
        // and the grammar's only error production aborts): nothing may enter
        // the lexer again, or the failed unit would be skipped and the parse
        // would recover (ORACLE: `<GARBAGE/>x` sizes an empty node).  The
        // `?` on the peek bails exactly this None.
        // `fonttable` can only start from `table` or a table-wrapping tag;
        // anything else is `fonttext` (whose items may still wrap fonts)
        Head::Table => parse_fonttable(p, lx)?,
        Head::Wrapper => {
            // `fonttable := font table n_font | …` vs `textitem := font text …`:
            // decided by the token *after* the wrapper
            match lx.peek_past_wrapper().ok()? {
                Head::Table => parse_fonttable(p, lx)?,
                _ => match parse_text(p, lx)? {
                    TextEnd::Closed(txt) => Label::Txt(Box::new(txt)),
                    // top level: `x<TABLE>` shifts the text into `opt_space`
                    TextEnd::AtTable => parse_fonttable(p, lx)?,
                    // a wrapper close at the top level before any cell —
                    // `</B>` cannot arrive here (the expat stack guarantees
                    // the match), but the grammar must not snap
                    TextEnd::AtClose => return None,
                },
            }
        }
        _ => match parse_text(p, lx)? {
            TextEnd::Closed(txt) => Label::Txt(Box::new(txt)),
            TextEnd::AtTable => parse_fonttable(p, lx)?,
            TextEnd::AtClose => return None,
        },
    };
    // `T_end_html` then the lexer's EOF — bison's `$accept : html EOF`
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

/// How a text run ended (`cell := T_cell fonttext …` vs the `opt_space`
/// reduce before a nested table).
enum TextEnd {
    /// the fonttext itself ended (`</TD>`, `</HTML>`, EOF): the accumulated
    /// spans snap into the returned `Txt` (C's single `mkText` per fonttext)
    Closed(Txt),
    /// a wrapper's close (`</FONT>`/`</B>`-family) — the items stay in the
    /// parser (C's list keeps accumulating across the wrapper), the caller
    /// consumes the close token
    AtClose,
    /// a `<TABLE>` token is next: the items accumulated so far are the
    /// pending `opt_space` string of the `table : opt_space T_table` arm
    AtTable,
}

/// `fonttable : table | font table n_font | italic table n_italic |
/// underline table n_underline | overline table n_overline | bold table
/// n_bold` (htmlparse.y:307-313) — only these five tags wrap a table.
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
                        p,
                        lx,
                        data,
                        cellborder,
                        hrule,
                        vrule,
                    )?))
                }
                // `font table` — a text run here is a syntax error at the
                // token that is not a table
                _ => return None,
            };
            p.fontstack.pop();
            // `n_font`/`n_bold`/…: the close must come next; the expat stack
            // guarantees it is the matching one
            match lx.next() {
                Ok(Tok::EndFont) => Some(inner),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `opt_space T_table` plus the `T_table` action (htmlparse.y:286-291): the
/// string shifted into `opt_space` must be space-only, and the reduction's
/// context line names the `<TABLE>` token (currtok has it).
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

/// `fonttext : text` — text items until the cell/label closes.  `text` needs
/// at least one item (`text : text textitem | textitem`), which only bites
/// inside a wrapper (`<FONT></FONT>` is a syntax error).
fn parse_text(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<TextEnd> {
    // `text : textitem+` — an immediate close is not a text item
    match Head::of(lx.peek().ok()?) {
        Head::Text | Head::Br | Head::Wrapper | Head::StyleText => {}
        _ => return None,
    }
    loop {
        match Head::of(lx.peek().ok()?) {
            Head::Text => {
                let Tok::Text(s) = lx.next().ok()? else { return None };
                p.append_item(s);
            }
            Head::Br => {
                let Tok::Br(just) = lx.next().ok()? else { return None };
                p.append_line(just);
            }
            Head::Wrapper | Head::StyleText => {
                // `font text n_font`-family: push, recurse, pop.  The inner
                // text's items stay in the parser (C's fitemList/fspanList
                // accumulate across the wrapper; `mkText` snaps once, at the
                // end of the whole fonttext)
                let tok = lx.next().ok()?;
                let before = p.item_count();
                p.push_font_tok(tok);
                match parse_text(p, lx)? {
                    TextEnd::AtClose => {}
                    // a table inside a wrapper's text: the opt_space reduce
                    TextEnd::AtTable => return Some(TextEnd::AtTable),
                    closed => return Some(closed),
                }
                p.fontstack.pop();
                if p.item_count() == before {
                    return None; // the inner `text` was empty
                }
                // `n_font`-family: the close is next (the expat stack
                // guarantees it matches)
                match lx.next() {
                    Ok(Tok::EndFont) => {}
                    _ => return None,
                }
            }
            // a wrapper's close stops this text run without snapping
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

/// `table : opt_space T_table { … } rows T_end_table opt_space { … }`
/// (htmlparse.y:283-302) with `rows`/`row`/`cells`/`cell` folded in and
/// `processTbl`'s row/column bookkeeping inline.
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
    // C: `bitarray_t is` in `processTbl` (htmltable.c:1201-1226) — the row
    // indices a ruled boundary sits below
    let mut ruled_rows = std::collections::BTreeSet::new();

    // `rows : row | rows row | rows HR row` — at least one row; an `<HR/>`
    // only between two
    let mut after_hr = false;
    loop {
        match lx.next() {
            // text between `<TABLE>` and the first `<TR>` (and between rows)
            // never reaches the parser: `characterData` only fires when
            // `inCell` (htmllex.c:724-742), and `<TABLE>` cleared that flag
            Ok(Tok::Row) => {
                after_hr = false;
                if have_row {
                    finish_row(
                        &mut tbl,
                        &mut occupied,
                        std::mem::take(&mut row),
                        row_index,
                    );
                    row_index += 1;
                }
                // addRow (htmlparse.c:1933-1936): `ROWS="*"` rules every row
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
                    return None; // leading HR, or two in a row
                }
                // `rows HR row` (htmlparse.y:321): `$1` is the last row seen,
                // and `processTbl` records its boundary as `r + 1`
                ruled_rows.insert(row_index + 1);
                after_hr = true;
            }
            Ok(Tok::HrStart) => {
                // `HR := T_hr T_end_hr`: the shift itself is only valid in
                // the between-rows state (leading HR errors AT the token,
                // currtok = `<HR>`); after the shift the close must be the
                // very next token, and any other token errors there (its
                // unit is produced first, so the XML checks fire first) —
                // ORACLE: `<TR></TR><HR></TABLE>` reports the mismatched tag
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
                    // trailing HR, or `rows` absent (`<TABLE></TABLE>`)
                    return None;
                }
                if have_row {
                    finish_row(
                        &mut tbl,
                        &mut occupied,
                        std::mem::take(&mut row),
                        row_index,
                    );
                }
                break;
            }
            _ => return None,
        }
    }

    // the trailing `opt_space` action (htmlparse.y:298-301): the text after
    // `</TABLE>` (inCell is on again there) must be space-only.  The reduce
    // happens at the token AFTER the string, and the error context carries
    // that lookahead's unit (ORACLE: `... </TABLE> y` reports ` y</HTML>`)
    let mut pending = String::new();
    loop {
        match Head::of(lx.peek().ok()?) {
            Head::Text => {
                let Tok::Text(s) = lx.next().ok()? else { return None };
                pending.push_str(&s);
            }
            // a non-text lookahead ends the string (the `_` below); the
            // reduction's lookahead still runs the lexer: a fatal in that
            // unit (the XML checks fire on production) aborts the parse
            // like C's T_error does — it must not be swallowed here (the
            // `?` on the peek bails exactly this None)
            _ => break,
        }
    }
    if non_space(&pending) {
        lx.grammar_error("Syntax error: non-space string used after </TABLE>");
        return None;
    }

    // htmltable.c:1201-1226 — `processTbl` populates the ruled bitarray from
    // the whole row list before its cell loop, so a cell in an early row
    // whose bottom lands on a later ruled boundary still carries the rule;
    // the port's rows finish as they are parsed, so the flag lands in a
    // second pass
    for cell in &mut tbl.cells {
        if ruled_rows.contains(&(cell.row + cell.rowspan)) {
            cell.hruled = true;
        }
    }
    Some(tbl)
}

/// `cells : cell | cells cell | cells VR cell` within one `row`, plus the
/// `cell` productions themselves.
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
                    return None
                };
                after_vr = false;
                have_cell = true;
                // `cell : T_cell fonttable T_end_cell | T_cell fonttext
                // T_end_cell | T_cell image T_end_cell | T_cell T_end_cell`
                let child = parse_cell_body(p, lx)?;
                match lx.next() {
                    Ok(Tok::EndCell) => {}
                    _ => return None,
                }
                // setCell (htmlparse.c:1944-1946): `COLUMNS="*"` vrules every
                // cell and clears any hrule it might have picked up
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
                // `VR := T_vr T_end_vr | T_VR` — the shift is only valid
                // between cells (leading VR errors AT the token, currtok =
                // `<VR>`); the open form then demands its close as the very
                // next token, like the HrStart arm above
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
                // `cells VR cell` (htmlparse.y:329): `$1` is the last cell
                if let Some(last) = row.last_mut() {
                    last.vruled = true;
                }
                after_vr = true;
            }
            // `T_end_row` belongs to `row : T_row cells T_end_row` — peek,
            // so the caller consumes it
            Head::EndRow => {
                return if after_vr || !have_cell {
                    None // trailing VR, or `cells` absent (`<TR></TR>`)
                } else {
                    Some(())
                };
            }
            _ => return None,
        }
    }
}

/// A cell's body: `fonttable | fonttext | image | empty`, decided by the
/// first token after `<TD>`.
fn parse_cell_body(p: &mut Parser, lx: &mut Lexer<'_>) -> Option<Label> {
    match Head::of(lx.peek().ok()?) {
        Head::Table => parse_fonttable(p, lx),
        Head::Wrapper => {
            match lx.peek_past_wrapper().ok()? {
                // a lexer Err is C's `T_error` — the parse aborts before any
                // token past the failed unit (see parse_html's arm; the `?`
                // above bails exactly this None)
                Head::Table => parse_fonttable(p, lx),
                _ => match parse_text(p, lx)? {
                    TextEnd::Closed(txt) => Some(Label::Txt(Box::new(txt))),
                    // `x<TABLE>` inside a cell shifts into the cell's
                    // `fonttable := table` arm's `opt_space`
                    TextEnd::AtTable => parse_fonttable(p, lx),
                    TextEnd::AtClose => None,
                },
            }
        }
        Head::Img => parse_image(lx),
        Head::Text | Head::Br => match parse_text(p, lx)? {
            TextEnd::Closed(txt) => Some(Label::Txt(Box::new(txt))),
            TextEnd::AtTable => parse_fonttable(p, lx),
            TextEnd::AtClose => None,
        },
        Head::Stop => {
            // `cell : T_cell T_end_cell` — the empty text body
            Some(Label::Txt(Box::new(p.finish_text_txt())))
        }
        _ => None,
    }
}

/// `image : T_img T_end_img | T_IMG` (htmlparse.y:338-340).
fn parse_image(lx: &mut Lexer<'_>) -> Option<Label> {
    match lx.next() {
        Ok(Tok::Img(src)) => Some(Label::Img(src)), // the coalesced form
        Ok(Tok::ImgStart(src)) => match lx.next() {
            Ok(Tok::EndImg) => Some(Label::Img(src)),
            _ => None,
        },
        _ => None,
    }
}

/// C `size_html_img` (htmltable.c:1082-1100) + the usershape lookup's own
/// diagnostics (gvusershape.c:700/:748): the image's box size — 0×0 with an
/// ERROR-class agerrorf when the usershape cannot be resolved — plus, for a
/// file C *would* load, this build's loud refusal (usershape embedding is
/// not ported; shapes.c:3058-3078 + htmltable.c:599-624).
pub fn size_image_cell(img: &Option<String>, env: &Env) -> Pt {
    let _ = env; // C reads GD_drawing(g)->dpi for the usershape dpi
    let src = img.as_deref().unwrap_or("");
    if src.is_empty() {
        // gvusershape_size's early return (gvusershape.c:817-819) feeds
        // size_html_img's (-1,-1) branch: the agerrorf, then a 0×0 box.
        // C's emit half then hits `assert(cp->src)` / `assert(cp->src[0])`
        // (htmltable.c:620-621) — the port reproduces the abort at emit.
        crate::common::err_stderr(&format!(
            "No or improper image file=\"{}\"\n",
            if img.is_none() { "(null)" } else { "" }
        ));
        return (0.0, 0.0);
    }
    // gvusershape_file_access (gvusershape.c:680-712): resolve and open.
    // The port has no Gvimagepath/SERVER_NAME machinery (TODO(port):
    // safefile's path list, utils.c:271-300); the name is taken relative to
    // the working directory, like C's empty-dir entry.
    match std::fs::File::open(src) {
        Err(e) => {
            crate::common::warn_stderr(&format!(
                "{} while opening {}\n",
                std::io::Error::from_raw_os_error(e.raw_os_error().unwrap_or(0)),
                src
            ));
            crate::common::err_stderr(&format!(
                "No or improper image file=\"{src}\"\n"
            ));
            (0.0, 0.0)
        }
        Ok(mut f) => {
            // imagetype (gvusershape.c): the loadable formats C embeds are
            // the ones this build refuses
            use std::io::Read as _;
            let mut magic = [0u8; 8];
            let n = f.read(&mut magic).unwrap_or(0);
            if image_format_recognized(&magic[..n]) {
                unimplemented_feature(
                    "usershape embedding for <IMG> in an HTML-like label",
                    "htmltable.c:599-624 + gvusershape.c (shapes.c:3058-3078)",
                );
            }
            // a recognized-file-system file with no known image header: C
            // fails the shape-library lookup with this warning
            crate::common::warn_stderr(&format!(
                "\"{src}\" was not found as a file or as a shape library member\n"
            ));
            crate::common::err_stderr(&format!("No or improper image file=\"{src}\"\n"));
            (0.0, 0.0)
        }
    }
}

/// `imagetype`'s magic table (gvusershape.c:177-233): GIF/PNG/JPEG/BMP/
/// PS/PDF/DOCX-ish/SVG.  SVG is text; check its spelling loosely.
fn image_format_recognized(magic: &[u8]) -> bool {
    if magic.len() < 4 {
        return false;
    }
    let head = &magic[..4];
    if head == b"GIF8"
        || head == b"\x89PNG"
        || head == b"%!PS"
        || head == b"%PDF"
        || head == b"BM\0\0"
    {
        return true;
    }
    // JPEG variants other than JFIF's first spelling
    if magic[0] == 0xff && magic[1] == 0xd8 && magic[2] == 0xff {
        return true;
    }
    magic.starts_with(b"<?xml") || magic.starts_with(b"<!--")
}

/// The P24 loud boundary, spelled the way `cli` prints
/// [`crate::layout::LayoutFailure::UnimplementedFeature`].  The sizing path
/// has no `Result` channel (C falls through to drawing), so this fails the
/// process the same way the CLI's refusal does: exit-shaped, zero stdout.
fn unimplemented_feature(feature: &str, anchor: &str) -> ! {
    crate::common::err_stderr(&format!(
        "{feature} is not implemented in this build ({anchor})\n"
    ));
    std::process::exit(1);
}

/// C: `findCol` (htmltable.c:1160-1183) — the first column run of
/// `colspan` cells in `row` with no occupied slot, scanning right from
/// `col`.  The occupied set is C's `PointSet` of (col, row) pairs.
fn find_col(ps: &std::collections::BTreeSet<(u16, u16)>, row: u16, mut col: u16, colspan: u16) -> u16 {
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

/// C: `processTbl`'s cell walk (htmltable.c:1203-1223) + `setCell`: the rows
/// are processed in order, each cell taking the first free column run
/// ([`find_col`]), the spans marking their slots occupied, and
/// `n_cols`/`n_rows` tracking the extremes.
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

// --------------------------------------------------------------------- lexer

/// A lexer token — C's `htmltokentype` (htmlparse.h:71-100) with the
/// payload each start tag carries.
#[derive(Clone)]
enum Tok {
    /// `T_html` / `T_end_html` — both the artificial wrapper units
    /// (htmllex.c:1051-1052) and an *explicit* `<HTML>`/`</HTML>` in the
    /// label; the grammar has exactly one slot for the close, so an explicit
    /// one is a syntax error (ORACLE: `<HTML><TABLE>…` → context
    /// `<HTML><HTML>`).
    Html,
    EndHtml,
    /// `T_string` — character data (only produced while `inCell`).
    Text(String),
    /// `br : T_br T_end_br | T_BR` — the payload is the ALIGN code.
    BrStart(u8),
    BrEnd,
    /// the coalesced self-closed/paired form (`T_BR`).
    Br(u8),
    Font(FontSpec),
    EndFont,
    /// `T_bold`-family; the tag decides what may wrap a table.
    Style(StyleTag),
    Table(Data, Option<i8>, bool, bool),
    EndTable,
    Row,
    EndRow,
    Cell(Data, u16, u16),
    EndCell,
    /// `HR : T_hr T_end_hr | T_HR` — the grammar needs the close as the very
    /// next token, so the open form is distinct (ORACLE-probed).
    Hr,
    HrStart,
    EndHr,
    Vr,
    VrStart,
    EndVr,
    /// `image : T_img T_end_img | T_IMG` — the payload is `SRC`
    /// (`None` = the attribute is absent).
    Img(Option<String>),
    ImgStart(Option<String>),
    EndImg,
    /// the lexer's `EOF` (htmllex.c:1061-1062, mode 2 after `</HTML>`).
    Eof,
}

/// Which font-style tag opened (`<B>`/`<I>`/`<U>`/`<O>`/`<S>`/`<SUP>`/
/// `<SUB>`); `fonttable` (htmlparse.y:307-313) accepts only the first four
/// plus `<FONT>`.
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

/// A fatal parse failure — the diagnostic bytes are already on stderr and
/// `HtmlDiag::error` is set.  C keeps parsing after `T_error`, but its
/// `ctx->error` guard silences every later print (htmllex.c:57-59) and the
/// grammar's only error production aborts (htmlparse.y:208), so failing
/// fast here is observationally identical.
struct Fail;

type P<T> = Result<T, Fail>;

/// A raw source span — the `prevtok`/`currtok` error context echoes the raw
/// bytes (htmllex.c:1084-1085).  The two synthetic wrapper units carry their
/// own text.
#[derive(Clone)]
enum Unit {
    Src(usize, usize),
    Syn(&'static str),
}

/// The grammar's look at the lookahead token, payloads dropped — a `Copy`
/// discriminant so a production can be chosen and *then* consume through
/// `next` (a borrowed `&Tok` would pin the lexer's queue across the arm).
/// `Wrapper` is exactly the five table-wrapping tags (`fonttable`'s set:
/// `T_font` and the BOLD/ITALIC/UNDERLINE/OVERLINE styles; Strike/Sup/Sub
/// never wrap a table); `Stop` is the three run-ending tokens `parse_text`
/// treats alike (`</TD>`, `</HTML>`, EOF).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    Table,
    Wrapper,
    /// the three styles that wrap *text* but never a table (`textitem`'s
    /// style set vs `fonttable`'s five)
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

/// The unit scanner + expat stand-in (`htmllex.c`).  Units are sliced with
/// `findNext` (:833-860), validated against an XML well-formedness subset
/// (the element stack, entity and character rules that expat enforces on the
/// reference build), and dispatched to the token callbacks.
struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    /// 0 = feed `<HTML>`, 1 = normal, 2 = feed `</HTML>`, then EOF
    /// (htmllex.c:1060-1075).
    mode: u8,
    /// expat's open-element stack, of **raw** spellings — expat's element
    /// matching is case-sensitive (`<TABLE>` is not closed by `</table>`)
    /// while the token dispatch below stays `strcasecmp` (htmllex.c:608+).
    /// The bottom entry is the artificial root, spelled the way C feeds it
    /// (`begin_html = "<HTML>"`, htmllex.c:1051).
    open: Vec<String>,
    /// `ctx->inCell` (htmllex.c:756): character data only becomes a token
    /// inside `<TD>` (and around the wrapper).
    in_cell: bool,
    prevtok: Unit,
    currtok: Unit,
    diag: &'a mut HtmlDiag,
    /// the lookahead queue (`next` pops the front; `peek` fills it)
    back: std::collections::VecDeque<Tok>,
    /// `charsetToStr(GD_charset(env->g))` — the expat encoding string.
    charset: &'static str,
    /// expat's input buffer tail: an incomplete UTF-8 sequence at the end of
    /// one XML_Parse chunk (isFinal=0) waits for the next chunk instead of
    /// failing; only the artificial `</HTML>` (isFinal=1) rejects it.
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

    // ------------------------------------------------------------- plumbing

    /// The next token.
    fn next(&mut self) -> P<Tok> {
        match self.back.pop_front() {
            Some(t) => Ok(t),
            None => self.produce(),
        }
    }

    /// `peek` fills the lookahead queue so the grammar can decide
    /// productions without consuming.  Borrows the queued token: cloning a
    /// `Tok` per lookahead copied every `Text` span / `Table` / `Cell` body
    /// twice on the grammar's decide-then-consume cycle (the token is popped
    /// by the very next `next`), so every caller classifies the lookahead
    /// through [`Head`] and takes payloads from `next` instead.
    fn peek(&mut self) -> P<&Tok> {
        if self.back.is_empty() {
            let t = self.produce()?;
            self.back.push_back(t);
        }
        Ok(self.back.front().expect("just pushed"))
    }

    /// The token after a `<FONT>`/`<B>`-family wrapper — the fonttable-vs-
    /// fonttext decision.  The wrapper token stays queued.  `Head`, not
    /// `&Tok`: the callers hand `lx` to the chosen production inside the
    /// match arms, which a live `&Tok` (borrowing the queue) would forbid.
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

    /// The expat line number at an absolute scan position
    /// (`XML_GetCurrentLineNumber`, htmllex.c:903-915), counted over the
    /// artificial stream — label line 1 is the label's first line.
    fn line_at(&self, pos: usize) -> usize {
        1 + self.s[..pos].iter().filter(|&&c| c == b'\n').count()
    }

    /// The line at the current scan position: the end of the last-fed unit,
    /// where expat's event pointer sits for an end-element callback.
    fn line(&self) -> usize {
        self.line_at(self.i)
    }

    /// `error_context` (htmllex.c:47-50): `... ` + prevtok + currtok + ` …`.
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

    /// `htmlerror` (htmllex.c:55-62) with the yacc "syntax error" message or
    /// one of the two nonSpace messages.
    fn grammar_error(&mut self, msg: &str) {
        let text = format!("{} in line {} \n", msg, self.line());
        self.diag.error(&text);
        let ctx = format!("... {} ...\n", self.context());
        self.diag.prev(&ctx);
    }

    /// The XML_STATUS_ERROR branch (htmllex.c:1093-1102): expat's message,
    /// line, and the two-token context.
    fn xml_error(&mut self, msg: &str) {
        let text = format!("{} in line {} \n", msg, self.line());
        self.diag.error(&text);
        let ctx = format!("... {} ...\n", self.context());
        self.diag.prev(&ctx);
    }

    /// `lexerror` (htmllex.c:68-73) at an explicit expat event position: no
    /// already-in-error guard here — every callback that reaches it prints,
    /// so a self-closed unknown element (startElement + endElement) prints
    /// twice.  The two callbacks see different positions
    /// (`XML_GetCurrentLineNumber`): the start tag's event is its opening
    /// `<`, while the endElement expat synthesizes for `<foo/>` fires with
    /// the position after the tag (ORACLE: `<GARBAGE⏎/>` reports line 1 then
    /// line 2).
    fn lex_error_at(&mut self, name: &str, line: usize) {
        self.diag.error = true;
        let text = format!("Unknown HTML element <{}> on line {} \n", name, line);
        self.diag.raw_error(&text);
    }

    // ------------------------------------------------------------- scanning

    /// `htmlllex` (htmllex.c:1056-1119): slice one unit, feed it, until a
    /// token comes out.
    fn produce(&mut self) -> P<Tok> {
        loop {
            let (span, direct): (Unit, Option<Tok>) = match self.mode {
                0 => {
                    self.mode = 1;
                    // expat's parser is created with `charsetToStr`, which
                    // spells the Big5 case "BIG-5" (input.c:806-826); the
                    // reference build's expat registers its builtin as
                    // "Big5", so the FIRST XML_Parse fails with
                    // XML_ERROR_UNKNOWN_ENCODING before any element is seen
                    // (htmllex.c:757 + :1093-1102).  The context is the
                    // synthetic <HTML> the feed just moved into place.
                    if self.charset == "BIG-5" {
                        self.prevtok =
                            std::mem::replace(&mut self.currtok, Unit::Syn("<HTML>"));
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
            // only a source unit advances the scan; the synthetic wrapper
            // units consume nothing (mode 2's position is already the end)
            if let Unit::Src(_, e) = span {
                self.i = e;
            }
            // C moves the token context before the feed (htmllex.c:1081-1085),
            // so the artificial close's diagnostics carry `</HTML>` as
            // currtok (ORACLE: `…</TABLE></HTML>` reports `... </HTML></HTML>
            // ...`)
            self.prevtok = std::mem::replace(&mut self.currtok, span.clone());
            if self.mode == 2 {
                // the artificial close is the final XML_Parse (isFinal=1): a
                // UTF-8 sequence still incomplete here is invalid, and expat
                // reports it at THIS position with the tail as the previous
                // token (ORACLE: `<HTML>Ã</HTML>`)
                if !self.utf8_pending.is_empty() {
                    self.utf8_pending.clear();
                    self.xml_error("not well-formed (invalid token)");
                    return Err(Fail);
                }
                // the artificial close went through expat like any unit
                // (htmllex.c:1063-1075): an inner element still open is its
                // "mismatched tag", and a root already closed by an explicit
                // `</HTML>` leaves `</HTML>` with nothing to match —
                // "not well-formed (invalid token)"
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

    /// `findNext` (htmllex.c:833-860): the next unit is `<…>`, a comment, or
    /// the characters up to the next `<`.  Returns the unit's end.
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
                // no `>` before the end of the label
                self.diag
                    .warn("Label closed before end of HTML element\n");
                self.s.len()
            } else {
                t + 1
            }
        } else {
            // text: run to the next `<`, rewriting known named entities
            while t < self.s.len() && self.s[t] != b'<' {
                if self.s[t] == b'&' && self.s.get(t + 1) != Some(&b'#') {
                    // `scanEntity` (utils.c:1082-1101): a known name becomes
                    // `&#NNN;` and the scan jumps past the `;`; anything else
                    // is left for expat to judge
                    t = self.scan_entity(t + 1);
                } else {
                    t += 1;
                }
            }
            t
        }
    }

    /// `eatComment` (htmllex.c:807-827): depth-count `<`/`>` (NOT `-->`).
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
            // the closing `>` sits at t-1; C demands `--` right before it
            let ok = t >= 3 && &self.s[t - 3..t - 1] == b"--";
            if !ok {
                self.diag.warn("Unclosed comment\n");
            }
            let _ = s;
        }
        t
    }

    /// `scanEntity` (utils.c:1082-1101) at the byte after `&`: a name of
    /// 2..=8 bytes with a `;` in the HTML-4 table rewrites to `&#NNN;` and
    /// the scan resumes after the `;`.  Returns the new position.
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

    // -------------------------------------------------- the expat stand-in

    /// Feed one unit: validate it the way expat does, run the element
    /// callbacks, and return the token they produced (if any).
    fn feed(&mut self, span: &Unit) -> P<Option<Tok>> {
        let (start, end) = match span {
            Unit::Src(a, b) => (*a, *b),
            Unit::Syn(_) => {
                // the artificial wrapper units are well-formed by construction
                return Ok(None); // their tokens were handed out directly in `produce`
            }
        };
        if self.s[start] == b'<' {
            if self.s[start..].starts_with(b"<!--") {
                // comment contents are invisible to the grammar
                return Ok(None);
            }
            self.feed_tag(start, end)
        } else {
            self.feed_text(start, end)
        }
    }

    /// Character data: entity/character validation, the `inCell` gate, and
    /// the `< 0x20` strip (htmllex.c:724-742).
    fn feed_text(&mut self, start: usize, end: usize) -> P<Option<Tok>> {
        let fed = self.text_unit_bytes(start, end);
        self.validate_char_data(&fed)?;
        if !self.in_cell {
            return Ok(None);
        }
        // expat normalizes character data to UTF-8: under ISO-8859-1 each
        // high byte becomes its two-byte encoding (the model's own
        // representation, so the measure path sees C's bytes)
        let fed = if self.charset == "ISO-8859-1" {
            super::text::expat_latin1_to_utf8(&fed)
        } else {
            fed
        };
        // characterData keeps only bytes >= 0x20 (htmllex.c:732-737)
        let kept: Vec<u8> = fed.iter().copied().filter(|&c| c >= b' ').collect();
        if kept.is_empty() {
            return Ok(None); // cnt == 0: no token at all
        }
        let text = decode_entities(&String::from_utf8_lossy(&kept));
        Ok(Some(Tok::Text(text)))
    }

    /// The bytes expat sees for a character-data unit: the raw slice with
    /// known named entities rewritten to `&#NNN;` (`findNext`'s text branch,
    /// htmllex.c:847-858).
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

    /// One `<…>` unit: XML validation, then the start/end callbacks.
    fn feed_tag(&mut self, start: usize, end: usize) -> P<Option<Tok>> {
        let b = &self.s[start..end];
        // expat validates the whole unit's encoding before the grammar runs
        self.validate_characters(b)?;
        let mut j = 1usize; // past '<'
        let end_tag = b.get(j) == Some(&b'/');
        if end_tag {
            j += 1;
        }
        // XML Name: a letter/underscore/colon start, then name chars
        let name_start = j;
        if !b.get(j).is_some_and(|&c| c.is_ascii_alphabetic() || c == b'_' || c == b':') {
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
        // attributes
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
                    if !b[j].is_ascii_alphabetic()
                        && b[j] != b'_'
                        && b[j] != b':'
                        && b[j] < 0x80
                    {
                        return Err(self.xml_fail("not well-formed (invalid token)"));
                    }
                    while j < b.len()
                        && (b[j].is_ascii_alphanumeric()
                            || matches!(b[j], b'_' | b'.' | b':' | b'-')
                            || b[j] >= 0x80)
                    {
                        j += 1;
                    }
                    // expat preserves the attribute's spelling; the items
                    // tables are matched case-insensitively at dispatch
                    // (`icmp`'s strcasecmp, htmllex.c:80-84) and the
                    // unknown-attribute warning echoes the raw bytes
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
                                    return Err(
                                        self.xml_fail("not well-formed (invalid token)")
                                    );
                                }
                                let raw = b[v0..j].to_vec();
                                j += 1;
                                self.validate_attr_value(&raw)?;
                                // XML attribute-value normalization: newlines
                                // (and tabs) become spaces in CDATA attrs,
                                // and expat hands out UTF-8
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
                                // unquoted attribute values are illegal XML
                                return Err(self.xml_fail("not well-formed (invalid token)"));
                            }
                        }
                    } else {
                        // XML requires every attribute to have a value
                        return Err(self.xml_fail("not well-formed (invalid token)"));
                    };
                    let val = String::from_utf8_lossy(&val).into_owned();
                    // expat substitutes character/entity references in
                    // attribute values before handing them to the element
                    // callbacks (htmllex.c:1048-1091 feeds each tag to
                    // XML_Parse), so `HREF="a&amp;b"` reaches hreffn as
                    // `a&b` and the anchor re-escapes it once
                    let val = decode_attr_entities(&val);
                    // XML attribute uniqueness is per exact spelling (names
                    // are case-sensitive); expat rejects the duplicate
                    if attrs.iter().any(|(k, _)| *k == key) {
                        return Err(self.xml_fail("duplicate attribute"));
                    }
                    attrs.push((key, val));
                }
            }
        }
        // element dispatch
        if end_tag {
            // expat's stack match is byte-exact: `</table>` does not close
            // `<TABLE>` (F5) — the case-insensitive matching is the token
            // dispatch inside `end_element` alone (htmllex.c:666+)
            let top = self.open.pop();
            if top.as_deref() != Some(name.as_str()) {
                if let Some(t) = top {
                    self.open.push(t);
                }
                return Err(self.xml_fail("mismatched tag"));
            }
            self.end_element(&name).map(Some)
        } else {
            // expat dispatches both callbacks through the same if/else
            // chain; an unknown element hits the chain's else twice when
            // self-closed (startElement then endElement, htmllex.c:659 and
            // :713) and `lexerror` has no already-in-error guard — the
            // doubled print is C's (ORACLE: `<GARBAGE/>` prints twice).
            // The two callbacks sit at different expat positions (see
            // [`Lexer::lex_error_at`]).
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
                // BR/HR/VR/IMG coalesce to the uppercase token, the others
                // produce both halves (htmllex.c:692-711)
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

    /// `startElement` (htmllex.c:608-660): the dispatch table plus `inCell`.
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
            // B/I/U/O/S/SUP/SUB take no attributes (mkFont's atts = NULL) —
            // anything on them is silently ignored (ORACLE-probed)
            "b" => Tok::Style(StyleTag::Bold),
            "i" => Tok::Style(StyleTag::Italic),
            "u" => Tok::Style(StyleTag::Underline),
            "o" => Tok::Style(StyleTag::Overline),
            "s" => Tok::Style(StyleTag::Strike),
            "sup" => Tok::Style(StyleTag::Sup),
            "sub" => Tok::Style(StyleTag::Sub),
            "br" => Tok::BrStart(br_attrs(attrs, self.diag)),
            "hr" => Tok::HrStart, // attributes are never processed (Q6)
            "vr" => Tok::VrStart,
            "img" => Tok::ImgStart(img_attrs(attrs, self.diag)),
            "html" => Tok::Html,
            // unreachable: feed_tag pre-filters the name against
            // [`Lexer::is_known_element_name`] (C reaches this arm only
            // through the same dispatch the filter transcribes)
            _ => {
                self.lex_error_at(name, self.line());
                return Err(Fail);
            }
        };
        Ok(tok)
    }

    /// `endElement` (htmllex.c:666-715).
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
            // unreachable: an end tag whose spelling matches the stack is
            // always a known element (see feed_tag's end_tag branch)
            _ => {
                self.lex_error_at(name, self.line());
                return Err(Fail);
            }
        };
        Ok(tok)
    }

    /// The element names `startElement`/`endElement` dispatch on
    /// (htmllex.c:608-715); anything else is `lexerror`'s territory.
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

    // --------------------------------------------------- expat validations

    fn xml_fail(&mut self, msg: &str) -> Fail {
        self.xml_error(msg);
        Fail
    }

    /// Character data through expat: entity references and character
    /// validity.
    fn validate_char_data(&mut self, fed: &[u8]) -> P<()> {
        let mut i = 0usize;
        while i < fed.len() {
            if fed[i] == b'&' {
                self.validate_entity(fed, i)?;
                // skip past the reference for character checks
                while i < fed.len() && fed[i] != b';' && fed[i] != b'&' {
                    i += 1;
                }
            }
            i += 1;
        }
        self.validate_characters(fed)?;
        Ok(())
    }

    /// One `&` at `i`: the five XML predefined names survive; anything else
    /// well-formed is "undefined entity"; malformed is "not well-formed".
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
            // XML 1.0 Char (expat rejects everything else)
            let ok = matches!(v, Some(c) if is_xml_char(c));
            return if ok {
                Ok(())
            } else {
                Err(self.xml_fail("reference to invalid character number"))
            };
        }
        let mut j = 0usize;
        while j < rest.len() && (rest[j].is_ascii_alphanumeric() || rest[j] == b'_' || rest[j] == b'.' || rest[j] == b'-') {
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

    /// The bytes expat actually validates: the model stores one char per
    /// input byte (the CLI's Latin-1 projection, P13), so `fed` - the UTF-8
    /// encoding of those chars - projects back to the source bytes.  A raw
    /// 0xFF therefore arrives as U+00FF (C3 BF) and must be checked as the
    /// single byte 0xFF, not as valid UTF-8.  `None` when a char falls
    /// outside the byte range (no parser-fed text can).
    fn expat_bytes(fed: &[u8]) -> Option<Vec<u8>> {
        let s = std::str::from_utf8(fed).ok()?;
        s.chars().map(|c| u8::try_from(c as u32).ok()).collect()
    }

    /// Character validity under the parser's encoding (htmllex.c:757): any
    /// byte is legal ISO-8859-1; UTF-8 sequences must be well-formed.
    fn validate_characters(&mut self, fed: &[u8]) -> P<()> {
        if !utf8_parser(self.graph_charset()) {
            return Ok(());
        }
        let Some(raw) = Self::expat_bytes(fed) else {
            return Err(self.xml_fail("not well-formed (invalid token)"));
        };
        // expat carries an incomplete trailing sequence across XML_Parse
        // calls (C feeds every unit with isFinal=0), so it waits for the next
        // chunk; the artificial `</HTML>` is the final call.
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

    /// Attribute values: `<` is illegal, entities are XML-5 only, and
    /// (UTF-8 parsers) the bytes must be well-formed.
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

    /// `charsetToStr(GD_charset(env->g))` (htmllex.c:757): the graph's
    /// `charset` attribute through `findCharset` (input.c:552-573), resolved
    /// once by the caller.
    fn graph_charset(&self) -> &'static str {
        self.charset
    }

    /// Whether a fatal diagnostic fired (for the caller's exit-code count).
    fn errored(&self) -> bool {
        self.diag.error
    }
}

/// BR/HR/VR/IMG self-closing coalescing (htmllex.c:692-711): the end token
/// collapses into the uppercase form when it immediately follows its start.
fn coalesce(first: &Tok, second: &Tok) -> Option<Tok> {
    Some(match (first, second) {
        (Tok::BrStart(a), Tok::BrEnd) => Tok::Br(*a),
        (Tok::HrStart, Tok::EndHr) => Tok::Hr,
        (Tok::VrStart, Tok::EndVr) => Tok::Vr,
        (Tok::ImgStart(s), Tok::EndImg) => Tok::Img(s.clone()),
        _ => return None,
    })
}

/// XML 1.0 `Char` (expat's character check).
fn is_xml_char(c: u32) -> bool {
    matches!(c,
        0x9 | 0xA | 0xD
        | 0x20..=0xD7FF
        | 0xE000..=0xFFFD
        | 0x10000..=0x10FFFF)
}

/// expat's attribute-value reference substitution: the five predefined
/// XML names and numeric character references become the characters they
/// denote.  The parser already validated the value, so every `&` has a
/// terminating `;`.  Characters are pushed as their UTF-8 bytes in the
/// port's byte-as-char convention (the SVG writer emits one byte per char).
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

/// Whether the parser's encoding validates UTF-8 sequences ("UTF-8") or
/// accepts every byte ("ISO-8859-1"; BIG-5 validation unmodeled — see
/// [`charset_to_str`]).
fn utf8_parser(charset: &str) -> bool {
    charset == "UTF-8"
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



/// C `doInt` (htmllex.c:179-196): `strtol` base-10 with exactly three
/// failure modes — no digits consumed, above max, below min — and **no
/// trailing newline** in any message (the next diagnostic glues onto the
/// same line, ORACLE-confirmed).  `Ok(v)` is the accepted value.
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

/// C `mkBR` (htmllex.c:583-586): `ctx->htmllval->i = UNSET_ALIGN`, then
/// `doAttrs(br_items, "<BR>")` — ALIGN ('r'/'l'/'n', else warn, :414-427)
/// plus `doAttrs`'s unknown-attribute fallthrough.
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

/// C `mkFont` (htmllex.c:540-555): the `textfont_t` default (`tf.size =
/// -1.0`), then `doAttrs(font_items, "<FONT>")` — COLOR, FACE and
/// POINT-SIZE through `doInt` (0..=255) plus `doAttrs`'s unknown-attribute
/// fallthrough.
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

/// C: the `<IMG>` attributes (img_items, htmllex.c:504-507) — only SRC and
/// SCALE exist; anything else warns.  `None` = the attribute is absent (C's
/// NULL `img->src`).
fn img_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> Option<String> {
    let mut src = None;
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "src" => src = Some(v.clone()),
            "scale" => {}
            _ => do_attrs_warn(diag, k, "<IMG>"),
        }
    }
    src
}

/// `doAttrs`'s fallthrough (htmllex.c:549-551): an unknown attribute name
/// warns with the element's canonical spelling.
fn do_attrs_warn(diag: &mut HtmlDiag, name: &str, elem: &str) {
    diag.warn(&format!("Illegal attribute {name} in {elem} - ignored\n"));
}

/// C: the `<TABLE>` attribute set (`tbl_items`, htmllex.c:436-459) — the
/// value handlers folded into one walk, `mkTbl`'s defaults intact.  Returns
/// the layout data, the CELLBORDER sentinel and the ROWS/COLUMNS flags.
fn table_attrs(
    attrs: &[(String, String)],
    diag: &mut HtmlDiag,
) -> (Data, Option<i8>, bool, bool) {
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
                // columnsfn (htmllex.c:248-257): only the first character is
                // checked — `*x` is accepted silently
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

/// C: the `<TD>` attribute set (`cell_items`, htmllex.c:461-484) — the
/// table set plus ROWSPAN/COLSPAN and BALIGN, minus CELLBORDER/COLUMNS/ROWS.
fn cell_attrs(attrs: &[(String, String)], diag: &mut HtmlDiag) -> (Data, u16, u16) {
    let mut d = Data::default();
    let (mut colspan, mut rowspan) = (1u16, 1u16);
    for (k, v) in attrs {
        match k.to_ascii_lowercase().as_str() {
            "align" => halign(&mut d, v, diag, " in TD"),
            "balign" => {
                // balignfn (htmllex.c:322-333)
                match v.to_ascii_uppercase().as_str() {
                    "LEFT" => d.flags |= BALIGN_LEFT,
                    "RIGHT" => d.flags |= BALIGN_RIGHT,
                    "CENTER" => {}
                    _ => diag.warn(&format!("Illegal value {v} for BALIGN in TD - ignored\n")),
                }
            }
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
            "colspan" => {
                // colspanfn (htmllex.c:366-379)
                match do_int(diag, v, "COLSPAN", 0, 65535) {
                    None => {}
                    Some(0) => diag.warn("COLSPAN value cannot be 0 - ignored\n"),
                    Some(n) => colspan = n as u16,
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
            "rowspan" => {
                // rowspanfn (htmllex.c:351-364)
                match do_int(diag, v, "ROWSPAN", 0, 65535) {
                    None => {}
                    Some(0) => diag.warn("ROWSPAN value cannot be 0 - ignored\n"),
                    Some(n) => rowspan = n as u16,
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
            _ => do_attrs_warn(diag, k, "<TD>"),
        }
    }
    (d, colspan, rowspan)
}

/// halignfn (table) / cell_halignfn (TD) — the TD spelling of the message
/// appends "in TD".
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

/// fixedsizefn (htmllex.c:270-279): TRUE sets the flag, FALSE is fine.
fn fixedsize(d: &mut Data, v: &str, diag: &mut HtmlDiag) {
    if v.eq_ignore_ascii_case("TRUE") {
        d.flags |= FIXED_FLAG;
    } else if !v.eq_ignore_ascii_case("FALSE") {
        diag.warn(&format!("Illegal value {v} for FIXEDSIZE - ignored\n"));
    }
}

/// sidesfn (htmllex.c:96-122): each letter ORs its side in, an unknown
/// character warns **without raising the warn flag** (`sidesfn` returns 0
/// and `doAttrs` ORs that into `ctx->warn`, htmllex.c:547 — ORACLE: no
/// `in label of` continuation), and the flags store is unconditional: even
/// a warned parse keeps its sides unless they cover all four
/// (htmllex.c:118-119).
fn sides(d: &mut Data, v: &str, diag: &mut HtmlDiag) {
    let mut flags = 0u16;
    for c in v.bytes() {
        match c.to_ascii_lowercase() {
            b'l' => flags |= BORDER_LEFT,
            b't' => flags |= BORDER_TOP,
            b'r' => flags |= BORDER_RIGHT,
            b'b' => flags |= BORDER_BOTTOM,
            _ => {
                // C prints the byte as a char and as a number; the model is
                // one char per byte, so the same byte renders both ways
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

/// stylefn (htmllex.c:134-161): tokens split on space or comma.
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

// -------------------------------------------------------------------- sizing

/// The font environment (`htmlenv_t.finfo`) plus the object identity C
/// carries in `htmlenv_t.obj` — `size_html_txt` substitutes every text
/// item's `str` through `strdup_and_subst_obj` before measuring it
/// (htmltable.c:993-995), and the mutation persists for the emit side.
#[derive(Clone)]
pub struct Env {
    pub size: f64,
    pub name: String,
    pub color: String,
    pub subst: SubstCtx,
}

/// `strdup_and_subst_obj0`'s substitution matrix (labels.c:287-325) as the
/// caller resolves it at html-size time.  Port-state notes: `l_str` follows
/// the creation order (the object's own label is not yet assigned while it
/// is made, so its own html table keeps the literal `\L`; sublabels see the
/// main label's text — for an html main label that is the raw string,
/// labels.c:142 `rv->text = gv_strdup(str)`), and the edge port names are
/// still NULL at size time (`chkPort` runs at utils.c:556/:564, after every
/// label surface is made), so `tp_str`/`hp_str` stay unset here exactly as
/// in C.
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
    /// The AGNODE case (labels.c:302-309): `\G` is the owning graph's name,
    /// `\N` the node's.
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

    /// The AGRAPH case (labels.c:295-301): `\G` is the graph's own name,
    /// `\N`/`\E`/`\T`/`\H` keep their literal defaults.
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

    /// The AGEDGE case (labels.c:310-325): `\T`/`\H` the endpoint names,
    /// `\E` `tail->head` (the port names are NULL at size time), `--`/`->`
    /// by directedness.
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

    /// Sets `l_str` (the main label's text — `tl->text`, labels.c:300/:307-309
    /// /:323-325).
    pub fn with_l(mut self, l: &str) -> Self {
        self.l_str = l.to_string();
        self
    }
}

/// `strdup_and_subst_obj` (labels.c:387-390 — `escBackslash` true, so `\\`
/// collapses to `\`; the plain-label scanners run with it false and keep
/// `\\`).  `\n`/`\l`/`\r` and unknown dyads re-emit as `\c` (the `default:`
/// arm, labels.c:376-378) — justification splits are processed later.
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

/// C: `size_html_txt`.
pub fn size_html_txt(txt: &mut Txt, env: &Env) {
    // htmltable.c:993-995 — every text item's `str` goes through
    // `strdup_and_subst_obj` before it is measured, and the substitution
    // persists in the item for the emit side.
    for span in &mut txt.spans {
        for item in &mut span.items {
            item.text = strdup_and_subst_obj(&item.text, &env.subst);
        }
    }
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
            tf.name.clone_from(&env.name);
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
            // shapes.c(htmltable.c):1110-1116 — the CELL's default pad: the
            // table's own CELLPADDING when the table set one, else
            // DEFAULT_CELLPADDING
            if tbl.data.flags & PAD_SET != 0 {
                tbl.data.pad
            } else {
                DEFAULT_CELLPADDING
            }
        } else {
            tbl.cells[i].data.pad
        };
        let border = if tbl.cells[i].data.flags & BORDER_SET == 0 {
            // shapes.c(htmltable.c):1117-1123 — the CELL's default border:
            // the table's CELLBORDER attr, else the table's own border ONLY
            // when the table set one, else DEFAULT_BORDER (the unset table
            // border is 0, not 1)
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
            // an <IMG> cell body sizes through the usershape cache
            // (htmltable.c:592-624); [`size_image_cell`] owns the diagnostics
            Label::Img(src) => size_image_cell(src, env),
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
        // shapes.c(htmltable.c):1140-1157 — the content size first, then the
        // FIXED branch (both WIDTH and HEIGHT on the cell) zeroes it and the
        // box is exactly the fixed WIDTH/HEIGHT (htmltable.c:1181-1182)
        let mut sz = (child_sz.0 + margin, child_sz.1 + margin);
        if tbl.cells[i].data.flags & FIXED_FLAG != 0 {
            if tbl.cells[i].data.width != 0 && tbl.cells[i].data.height != 0 {
                // htmltable.c:1168-1173 — too small for the content warns
                // (`rv = 1`, through [`sizing_warn`]) unless the body is an
                // image (`cp->child.kind != HTML_IMAGE`, htmltable.c:1169)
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
    // shapes.c(htmltable.c):1694-1712 — the table's FIXED branch; the warns
    // are `rv = 1` sites ([`sizing_warn`])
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
    tbl.data.b.1 = (wd.max(tbl.data.width as f64), ht.max(tbl.data.height as f64));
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
pub fn pos_html_tbl(
    tbl: &mut Tbl,
    pos: (Pt, Pt),
    sides: u8,
    parent_pen: Option<&str>,
) {
    // htmltable.c:1558-1559 — a nested table takes its enclosing cell's
    // pencolor when it has none of its own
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

/// C: `ROUND`.
fn round_i(v: f64) -> i64 {
    v.round() as i64
}

/// C: `pos_html_cell`.
fn pos_html_cell(cell: &mut Cell, pos: (Pt, Pt), sides: u8, parent_pen: Option<&str>) {
    // htmltable.c:1408-1409 — the cell inherits the enclosing table's
    // pencolor when unset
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
        // an `<IMG>` body has no child tree to place (C positions the
        // image box in the emit half, htmltable.c:1828)
        Label::Img(_) => {}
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

/// C: `getPenColor` (htmltable.c:1845-1855) — the owning object's `pencolor`
/// attribute, else its `color`, else none.  C's `agget` yields `""` for a
/// declared-but-unset attribute and `NULL` for an undeclared one, and both
/// fail the `str[0]` test, so the caller passes its two reads straight in.
pub fn get_pen_color<'a>(pencolor: Option<&'a str>, color: Option<&'a str>) -> Option<&'a str> {
    if pencolor.is_some_and(|s| !s.is_empty()) {
        pencolor
    } else if color.is_some_and(|s| !s.is_empty()) {
        color
    } else {
        None
    }
}

/// C: `make_html_label`'s text tail — center the box and report the dimen.
pub fn finish_txt_box(txt: &mut Txt) -> (f64, f64) {
    let wd2 = txt.b.1.0 / 2.0;
    let ht2 = txt.b.1.1 / 2.0;
    txt.b = ((-wd2, -ht2), (wd2, ht2));
    (txt.b.1.0 - txt.b.0.0, txt.b.1.1 - txt.b.0.1)
}

/// C: `make_html_label`'s table tail — seed the root table's pen color from
/// the owning object (htmltable.c:1912-1914), center, then `pos_html_tbl`.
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
            Label::Txt(_) | Label::Img(_) => false,
        }
    })
}

/// C: `portToCell`/`portToTbl` (htmltable.c:877-912) as one walk over the
/// positioned parse: the table's own `PORT` first, then each cell's own
/// `PORT`, then a nested table (case-insensitive `strcasecmp`).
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

/// C: `html_port` (htmltable.c:918-934) — the box and side mask of the cell
/// whose `PORT` attribute names `portname`.  The parse `pos_html_tbl` ran at
/// label time, so every `Data::b` is absolute (node-relative).
pub fn html_port(tbl: &Tbl, portname: &str) -> Option<((Pt, Pt), u8)> {
    let d = port_to_tbl(tbl, portname)?;
    Some((d.b, d.sides))
}
