//! The engine contract (RULEBOOK §6, Ruling P25): one pluggable trait every
//! layout engine plugs into, mirroring C's single-entry `gvlayout` plugin
//! API, plus the per-call context and the failure type the contract raises.
//!
//! * **Selection is not here.** `gvc::Engine` maps the CLI spellings (`-K`
//!   and the `layout=` attribute) onto plugin objects, and those semantics
//!   are T12-frozen; the trait never sees CLI names.
//! * **Renderers stay engine-blind** (P23). Engines communicate results only
//!   through `cgraph::model::Layout`'s documented emit-surface fields.
//! * **Engines depend downward only** (design §5): the engine impls use the
//!   model and `common`, never `rich` or `gvc`. Since T1.5 the nop
//!   implementation body lives here too ([`nop`], relocated from `gvc.rs`
//!   per RULEBOOK §6 ledger item 5, once the shape/port stack and the
//!   float-parse family it consumed moved into `common`), and since T2 the
//!   dot engine lives in [`dot`] — one module per `lib/dotgen` C file.
//!   `gvc.rs` keeps the plugin objects and calls the engines across the
//!   module boundary.
//!
//! Interface evolutions are ledgered with their reason (RULEBOOK §6): this
//! module's `ctx` parameter is the first evolution beyond C's two vtable
//! methods, and a [`LayoutCtx`] member beyond design §2's two requires a
//! ledgered ruling.

pub mod dot;
pub(crate) mod fdp;
pub mod neato;
pub mod nop;
pub(crate) mod osage;
pub(crate) mod patchwork;
pub mod support;
pub(crate) mod circo;
pub(crate) mod sfdp;
pub(crate) mod twopi;

use std::borrow::Cow;

use crate::cgraph::model::Graph;

/// Mirrors gvlayout_engine_s (gvplugin_layout.h:24-27). One impl per engine.
///
/// The three failure classes ride the two channel types exactly as
/// RULEBOOK DEV-009 pins them: CONTINUE sites record in `ctx`'s diagnostics
/// sink and the layout finishes and emits; ABORT sites return
/// `Err(LayoutFailure::Aborted)` (zero stdout, exit 1); C's `assert(0)`
/// invariant translations (the compound.c:64-67 family, asserts live in the
/// reference build) stay documented Rust panics carrying the C anchor —
/// never an `Err`, never a silent substitute.
pub trait LayoutEngine {
    /// gvlayout_engine_s.layout — compute geometry for one root graph.
    /// Must leave the emit surface (§3.2) filled for every node/edge/cluster.
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure>;

    /// gvlayout_engine_s.cleanup — vtable fidelity + gvevent re-layout
    /// parity. C calls it only from gvFreeLayout (gvlayout.c:113-115) and
    /// gvevent.c:470, both after emit; it prints nothing. Rust ownership
    /// makes it a no-op for dot; it exists so the plugin surface matches C.
    fn cleanup(&self, g: &mut Graph);
}

/// One recorded diagnostic — an `agerr` entry. C's `agerr` prints its
/// `Error: `/`Warning: ` prefix and text to stderr immediately
/// (agerror.c:111-112) and folds the level into the process-global
/// `agmaxerr` (agerror.c:141); the port records instead, so the text and the
/// order the layout raised them survive to the CLI's single diagnostics pass
/// (T8's recorded-error → exit-code wiring).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    /// The level the site used (`agerrlevel_t`, cgraph.h:948).
    pub level: DiagLevel,
    /// The formatted message, without the `Error: `/`Warning: ` prefix —
    /// prefixes are added at print time, like `agerror.c`'s `errf`. An
    /// `AGPREV` continuation (`agerr(AGPREV, …)`, e.g. init_nop's
    /// `as required by the -n flag`) appends to the previous record's text;
    /// it is never a record of its own.
    pub text: String,
}

/// `agerrlevel_t` (cgraph.h:948) reduced to the levels layout sites raise:
/// C's `{ AGWARN, AGERR, AGMAX, AGPREV }` — `AGMAX` normalizes to `AGERR`
/// (agerror.c:137) and `AGPREV` continues the previous record, so neither
/// needs a variant here. The order mirrors C's (`AGWARN` < `AGERR`), which
/// is what [`Diagnostics::max_level`] folds over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagLevel {
    /// `AGWARN` — printed with the `Warning: ` prefix.
    Warn = 0,
/// `AGERR` — printed with the `Error: ` prefix; an error here is what
/// makes the run exit 1 through the recorded-error counter
/// (cmd/dot/dot.c:74,81: `graphviz_exit(MAX(rc, r))`).
    Err = 1,
    /// NOT an `agerrlevel_t` value: the pathplan library's `prerror`
    /// (shortest.c:26-27) — `fprintf(stderr, "lib/pathplan/%s:%d: %s\n",
    /// __FILE__, __LINE__, msg)`, printed verbatim, no prefix.  It rides
    /// this ordered channel because C prints it at raise time, in sequence
    /// with the `agerr` records; it never folds into `agmaxerr`, so
    /// [`Diagnostics::max_level`] ignores it.
    Raw = 2,
}

/// The `agerr` channel as a value: the records in the order the layout
/// raised them, plus `agmaxerr`'s max-level read (agerror.c:141, 183).
///
/// CONTINUE-class failures (RULEBOOK DEV-009) are records here — the layout
/// finishes and emit runs normally — never `Err(LayoutFailure)`; the
/// recorded-error → exit-code wiring is T8's diagnostics completion.
// TODO(port): T8 consumes this channel at the CLI/wasm boundary — print each
// record with its `Error: `/`Warning: ` prefix at C's point in the stderr
// stream, fold `reset()` into the per-graph exit like cmd/dot/dot.c:74,81,
// and then upgrade DEV-005's stderr subset-match to full equality. Until
// then nothing prints from here, which is why the M0 nop path keeps its own
// diagnostic delivery (LayoutFailure::Nop + `common::warn_stderr`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    records: Vec<Diag>,
}

impl Diagnostics {
    /// True when nothing was recorded.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The records in raising order (`agerr` has no other ordering).
    pub fn iter(&self) -> impl Iterator<Item = &Diag> {
        self.records.iter()
    }

    /// `agerrors()` / `agmaxerr` (agerror.c:141, 183): the maximum level
    /// recorded, `None` when nothing was raised (C's counter then reads 0).
    pub fn max_level(&self) -> Option<DiagLevel> {
        self.records
            .iter()
            .map(|d| d.level)
            .filter(|l| *l != DiagLevel::Raw)
            .max()
    }

    /// `agerr`/`agerrorf`/`agwarningf`: append one record.
    pub fn record(&mut self, level: DiagLevel, text: impl Into<String>) {
        self.records.push(Diag {
            level,
            text: text.into(),
        });
    }

    /// The html label sites print at raise time (like C's `agerr`) and only
    /// need the level counted for the exit code, so their records carry no
    /// text — the drain prints nothing for them while [`Self::max_level`]
    /// and [`Self::reset`] still fold the level in.
    pub fn record_count_only(&mut self, level: DiagLevel) {
        self.records.push(Diag {
            level,
            text: String::new(),
        });
    }

    /// `agerr(AGPREV, …)`: append `text` to the *last* record instead of
    /// pushing one — C's continuation level skips the `Error: `/`Warning: `
    /// prefix (agerror.c:111-113) and keeps the previous record's level
    /// (agerror.c:139-141), so the printed bytes continue the same line
    /// (init_nop's `as required by the -n flag`, neatoinit.c:1357). With
    /// nothing recorded yet the contract is still total: a plain record
    /// holding just `text` is pushed (C's `agerrno` then sits at its zero
    /// value, `AGWARN`).
    pub fn record_prev(&mut self, text: &str) {
        match self.records.last_mut() {
            Some(diag) => diag.text.push_str(text),
            None => self.record(DiagLevel::Warn, text),
        }
    }

    /// Print every text record now, in raise order, and clear the channel.
    ///
    /// C's `agerr` prints at raise time (agerror.c:111-112); the port defers
    /// the channel to the CLI's single drain.  A site that must print
    /// immediately (an `err_stderr` C orders after earlier warnings) flushes
    /// the pending records first so the interleaving matches C — and the
    /// cleared channel keeps the drain from repeating them.  Count-only
    /// records print nothing; their levels are folded by the caller's own
    /// record when the exit code matters.
    pub fn flush_stderr(&mut self) -> Option<DiagLevel> {
        for d in &self.records {
            if d.text.is_empty() {
                continue;
            }
            match d.level {
                DiagLevel::Err => crate::common::err_stderr(&d.text),
                DiagLevel::Warn => crate::common::warn_stderr(&d.text),
                // prerror: the text already carries C's
                // `lib/pathplan/<file>:<line>: ` prefix
                DiagLevel::Raw => crate::common::raw_stderr(&d.text),
            }
        }
        let max = self.max_level();
        self.records.clear();
        max
    }

    /// [`Self::flush_stderr`] for a caller that keeps running afterwards:
    /// the worst flushed level rides the channel as a count-only record so
    /// the per-graph exit code still sees it (C's `agerrors` never forgets
    /// a raised level; only the printed bytes are consumed).
    pub fn flush_stderr_keep_level(&mut self) {
        if let Some(level) = self.flush_stderr() {
            self.record_count_only(level);
        }
    }

    /// `agreseterrors()` (agerror.c:185-189): return the recorded maximum
    /// and clear the channel — per graph, like cmd/dot/dot.c:74.
    pub fn reset(&mut self) -> Option<DiagLevel> {
        let max = self.max_level();
        self.records.clear();
        max
    }
}

/// What dotgen consumes from the *process* around one layout call. C's
/// vtable takes only `graph_t *`, so everything else reaches dotgen through
/// process globals or `GD_drawing`; review I3 fixed this set at exactly the
/// two members below — member 1 is design §2's verbose/diagnostics sink
/// (`verbose` + `diagnostics`), member 2 the process globals C reads at
/// layout time (dotgen only *copies* `GD_gvc`/`GD_charset` —
/// dotinit.c:350-351, dotsplines.c:793,1205 — it never reads them, and the
/// per-graph facts C reaches via `GD_drawing` (quantum/dpi/size/page/ratio/
/// margin, parsed by `graph_init`, input.c:600-711) are the engine's own
/// state, initialized by dotinit in T2 — design §3.1).
///
/// This `ctx` parameter is the first RULEBOOK §6 interface evolution beyond
/// C's two vtable methods; a member beyond these two is a ledgered ruling.
#[derive(Default)]
pub struct LayoutCtx {
    /// C's process global `Verbose` (globals.h:53, `EXTERN unsigned char
    /// Verbose`) — design §2 member 1's tracing half: the `if (Verbose)`
    /// progress sites (rank.c:535, mincross.c:726,822,867,1014) read this
    /// flag, the `agerr` text they interleave with rides
    /// [`Self::diagnostics`]. The port widens C's `unsigned char` to `i32`
    /// (the level is a small non-negative count; cli's
    /// `Options::verbose: bool` threads through as 0/1 when T2's dotinit
    /// consumes it). Default 0 is C's zero-initialized global; nothing
    /// reads it until T2's rank/mincross ports.
    pub verbose: i32,
    /// The `agerr` channel (see [`Diagnostics`]). C's `agerrorf` sites print
    /// and count immediately; the port records here, in order.
    pub diagnostics: Diagnostics,
    /// C's process global `Concentrate` (globals.h:62 — "if parallel edges
    /// should be merged"): parsed from the `concentrate` attribute by
    /// `graph_init` (input.c:700-701), read by dotgen at class2.c:214,269
    /// and position.c:132. `false` is C's zero-initialized global; T2's
    /// dotinit feeds it from the attribute.
    pub concentrate: bool,
}

/// Why a layout did not (fully) happen. Every variant carries the pieces of
/// C's message so the CLI can reproduce the exact wording, order and exit
/// codes. ABORT-class failures (RULEBOOK DEV-009) come back as `Err` from
/// [`LayoutEngine::layout`]; CONTINUE-class ones are records in
/// [`LayoutCtx::diagnostics`] and the layout finishes and emits.
///
/// Lives below the engines deliberately: engine modules raise these without
/// importing `gvc` (design §5, "engines don't import gvc"); `gvc`
/// re-exports the type, so the historical `gvc::LayoutFailure` paths
/// (cli.rs, the tests, the wasm binding) keep resolving.
/// The nop path's diagnostic payload, boxed behind
/// [`LayoutFailure::Nop`] so the enum stays small for every other arm.
#[derive(Clone, Debug, PartialEq)]
pub struct NopDiagnostics {
    /// `bad_pos` holds
    /// one `(node, pos)` pair per unparseable non-empty `pos` value, in node
    /// creation order (the `user_pos` call, neatoinit.c:140) — these print even
    /// when every node is otherwise exempt from the position check (probed: a
    /// `cluster`-prefixed node with a malformed `pos` errors here, still
    /// renders, and the run exits 1 through `agerrors`). At most one `no_pos`
    /// follows: the first node without a position, with the graph name for
    /// `node %s in graph %s has no position` + `as required by the -n flag`
    /// (neatoinit.c:529, 1357). `port_warnings` holds the edge
    /// initialization's `chkPort` diagnostics (neatoinit.c:142-145, texts
    /// without the `Warning: ` prefix) — C prints them *between* the two:
    /// `user_pos` runs first, the edge walk second, `init_nop`'s scan last.
    pub bad_pos: Vec<(String, String)>,
    pub port_warnings: Vec<String>,
    pub no_pos: Option<(String, String)>,
    /// the per-node records that raise *before* the failure surfaces:
    /// `neato_init_node_edge`'s node loop interleaves each
    /// `common_init_node`'s shape diagnostics with that node's
    /// `user_pos` error (neatoinit.c:128-138), all of it ahead of the
    /// edge walk's `port_warnings` and `init_nop`'s scan — C prints
    /// through `agerr` at raise time, so the order is the byte law.
    /// Texts carry their own trailing newline, without the
    /// `Error: `/`Warning: ` prefix; count-only records ride as empty
    /// texts (the CLI prints nothing for them).
    pub pre: Vec<(crate::layout::DiagLevel, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutFailure {
    /// The nop path's failure (`neato_layout` → `init_nop`); the payload
    /// carries the raise-order diagnostics verbatim (see
    /// [`NopDiagnostics`]).
    Nop(Box<NopDiagnostics>),
    /// A whole engine whose layout this build has not ported (documented
    /// boundary; upstream runs a real layout here — probed `-Kneato
    /// -Tcanon` succeeds). The payload is the engine's canonical spelling
    /// (`gvc::Engine::name()`), not the selection enum: the contract carries
    /// text, so engines and the CLI never need `gvc`'s names (P25).
    Unimplemented(&'static str),
    /// A P24 loud boundary (RULEBOOK §0.5) inside a *ported* engine: a
    /// known-unported C feature was actually reached, so the run fails
    /// loudly — exit 1, zero stdout bytes — naming both the feature and its
    /// C source anchor. A guard of this kind must never fire on the accepted
    /// corpus.
    UnimplementedFeature {
        /// The feature, phrased the way the boundary names it (e.g.
        /// `the splines=ortho router`).
        feature: &'static str,
        /// The C anchor, `file:line` form (e.g. `dotsplines.c:32`).
        anchor: &'static str,
    },
    /// An ABORT-class failure (RULEBOOK DEV-009): C prints the message
    /// through `agerrorf` and calls `graphviz_exit(EXIT_FAILURE)` on the
    /// next line — zero stdout bytes, exit 1. The layout does not finish,
    /// so this is `Err(LayoutFailure)`, never a [`LayoutCtx::diagnostics`]
    /// record. First site: ns.c:1061 (T3's `x_cutval`).
    ///
    /// C renders `agerrorf`'s format arguments at abort time, so a site
    /// whose C literal has format arguments — `install_in_rank, line %d: …`
    /// (mincross.c:1157-1190), whose first `%d` is the compile-time
    /// `__LINE__` — carries its payload as [`Cow::Owned`]: the rendered
    /// bytes, `agnameof` spellings included, exactly as C's stderr reads. A
    /// site whose literal takes no arguments stays [`Cow::Borrowed`].
    Aborted {
        /// C's message *including* its trailing newline: `agerrorf` prints
        /// the formatted buffer verbatim (agerror.c:86-125 — the
        /// `errf(buf)` yield and the `Error: ` prefix add nothing else), so
        /// `overflow when calculating virtual weight of edge\n`
        /// (mincross.c:1726) is exactly one newline on C's stderr.
        /// Printers therefore add nothing: emit `Error: {message}` with no
        /// appended `\n`. Argument-free literals ride [`Cow::Borrowed`];
        /// sites C renders from format arguments ride [`Cow::Owned`] (see
        /// the variant docs).
        message: Cow<'static, str>,
        /// The C anchor, `file:line` form (e.g. `mincross.c:1726`).
        anchor: &'static str,
    },
}
