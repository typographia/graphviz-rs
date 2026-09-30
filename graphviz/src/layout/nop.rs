//! The nop layout body — `neato_layout`'s `Nop` branch (neatoinit.c:1349-1361)
//! reduced to its model-visible effects: `neato_init_graph`'s `Ndim`,
//! `user_pos`'s per-node `pos` parse into the coordinate cache, `addZ`, and
//! `init_nop`'s position check.  M1 T1.5 relocation (RULEBOOK §6 ledger item
//! 5, design §4): moved verbatim from `gvc.rs` now that the shape stack and
//! the float-parse family it needs live in `common` — this module imports
//! only `common`/`cgraph` (plus `render::fmt`, the RULEBOOK §1 float→text
//! channel, for `addZ`'s `%lf`) and never `rich`/`gvc` (design §5 DAG).
//! `gvc::NopEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`nop`] across the module boundary.

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::collect_unrecognized_ports;
use crate::common::strconv::{c_strtod, c_strtol};
use crate::common::warn_stderr;
use crate::layout::LayoutFailure;
use crate::render::fmt::fmt_f;

/// `neato_layout`'s `Nop` branch (neatoinit.c:1349-1361), reduced to its
/// model-visible effects: `neato_init_graph`'s `Ndim`, `user_pos`'s per-node
/// `pos` parse into the coordinate cache, `addZ`, and `init_nop`'s position
/// check. Both nop levels share it — `Nop = 1` vs `Nop = 2` only changes the
/// rendering geometry (adjust, edge-spline reuse), which lands with Tasks
/// 14/15.
pub(crate) fn nop(g: &mut Graph) -> Result<(), LayoutFailure> {
    let ndim = neato_init_graph_ndim(g);
    g.layout.ndim = ndim;

    // `neato_init_node_edge` → `user_pos` per node, creation order
    // (neatoinit.c:76-140). A missing `pos` attribute (`posptr == NULL`) or
    // an empty value returns quietly; an unparseable non-empty value errors
    // per node and leaves the node without a position.
    let node_len = g.iter_nodes().count();
    let mut pos: Vec<Option<[f64; 2]>> = vec![None; node_len];
    // `ND_pos(n)[2]` scaled back to points, for addZ (see `z_points`)
    let mut z_points: Vec<f64> = vec![0.0; node_len];
    let mut bad_pos: Vec<(String, String)> = Vec::new();

    let mut index = 0;
    while index < node_len {
        let node = g.node(index);
        let raw = node.attrs.get("pos").unwrap_or_default();
        if raw.is_empty() {
            index += 1;
            continue;
        }
        // `if (Ndim >= 3 && sscanf(p, "%lf,%lf,%lf%c", …) >= 3)`, else the
        // two-double form; the literal `,` of a scanf format matches exactly
        // that byte, so whitespace may surround the numbers but not the comma
        // (probed: `" 1, 2"` parses, `" 3 , 4 "` does not).
        let parsed = if ndim >= 3 {
            sscanf_doubles(raw, 3)
        } else {
            None
        };
        match parsed.or_else(|| sscanf_doubles(raw, 2)) {
            Some(values) => {
                pos[index] = Some([values[0], values[1]]);
                // `PSinputscale = 72` divides every component into inches;
                // addZ multiplies the third back for the `z` rewrite, which
                // round-trips to the attribute's own number.
                if values.len() > 2 {
                    z_points[index] = values[2];
                } else if ndim > 2 {
                    // `if (N_z && … sscanf(p, "%lf", &z) == 1) pvec[2] = z /
                    // PSinputscale; else jitter3d(np, nG);` — with the default
                    // `Jitter = 0` the jitter is a no-op (probed: junk `z`
                    // yields `z=0.000000`), so the attribute value wins.
                    if let Some(z) = g
                        .attr_def(&[], AttrCat::Node, "z")
                        .and_then(|_| g.node(index).attrs.get("z"))
                        .and_then(c_strtod)
                        .map(|(v, _)| v)
                    {
                        z_points[index] = z;
                    }
                }
            }
            None => bad_pos.push((node.name.clone(), raw.to_string())),
        }
        index += 1;
    }
    g.layout.pos_attr = pos.clone();

    add_z(g, ndim, &z_points);

    // `neato_init_node_edge`'s second loop (neatoinit.c:142-145):
    // `neato_init_edge` → `common_init_edge` → `chkPort`/`portfn`, whose
    // `unrecognized()` warnings reach stderr here — after every node's
    // `user_pos` diagnostic and before `init_nop`'s position check (probed).
    // Collected rather than printed so a *failing* layout can report them in
    // C's order (user_pos errors first, port warnings second, the no-position
    // error last); a successful layout prints them right here, which is the
    // same position on stderr because nothing else prints before the render.
    let port_warnings = collect_unrecognized_ports(g);

    // `init_nop`'s scan (neatoinit.c:526-534): the first node without a
    // position — unless its *name* starts with `cluster` (case sensitive,
    // `startswith`) — fails the layout.
    let graph = g.name.clone();
    let mut no_pos = None;
    for (id, node) in g.iter_nodes() {
        if pos[id].is_none() && !node.name.as_bytes().starts_with(b"cluster") {
            no_pos = Some((node.name.clone(), graph));
            break;
        }
    }
    if no_pos.is_some() || !bad_pos.is_empty() {
        // `init_nop` returned before `neato_set_aspect` copied `ND_pos` into
        // `ND_coord`, so every node renders at the origin — including the
        // ones whose `pos` parsed. The cache stands for `ND_coord` downstream
        // (rich + plain both read it), so drop the parsed values here.
        g.layout.pos_attr = vec![None; node_len];
        return Err(LayoutFailure::Nop {
            bad_pos,
            port_warnings,
            no_pos,
        });
    }
    for text in &port_warnings {
        // C's port-warning formats end in `\n` (shapes.c:364, 2894-2896);
        // `warn_stderr` prints its text verbatim (DEV-005), so the newline
        // rides here.
        warn_stderr(&format!("{text}\n"));
    }
    nop_init_edges(g);
    Ok(())
}

/// `nop_init_edges` (neatoinit.c:365-392) + `user_spline`
/// (neatoinit.c:263-347): with `Nop >= 2` and a declared edge `pos`
/// attribute, an edge whose `pos` parses carries that spline verbatim and
/// `spline_edges_` skips re-routing it (`useEdges = Nop > 1`).  M1 T2 (design
/// §3.2's `splines` row): the splines land in
/// [`crate::cgraph::model::Layout::splines`] — the emit surface the
/// engine-blind renderers read — instead of a render-side channel; the
/// grammar lives once in [`crate::common::spline`].  Runs where C runs it,
/// after `init_nop`'s position check and before `compute_bb` (neatoinit.c:541,
/// 549), so a failed layout captures nothing.  C's malformed-`pos`
/// `agwarningf`s are once-per-process renderer diagnostics — unported here as
/// before (RULEBOOK DEV-005's stderr subset); a malformed value parses to
/// `None` and the edge is routed, byte-identically.  The values stay the
/// attribute's own numbers (the `pos_attr` precedent): the render pass
/// translates its copies with the geometry.
fn nop_init_edges(g: &mut Graph) {
    if g.edges.is_empty() {
        return; // `agnedges(g) == 0` — AllEdges, nothing to capture
    }
    if g.layout.nop_level < 2 || g.attr_def(&[], AttrCat::Edge, "pos").is_none() {
        return; // `!E_pos || Nop < 2` — NoEdges
    }
    let directed = matches!(g.kind, crate::cgraph::model::GraphKind::Digraph);
    g.layout.splines = (0..g.edges.len())
        .map(|i| {
            let e = &g.edges[i];
            // arrow_flags(e, &stype, &etype) — user_spline's first act
            // (neatoinit.c:274); the flags ride every parsed group
            let (sflag, eflag) = crate::common::spline::arrow_flags(
                directed,
                e.attrs.get("dir").filter(|v| !v.is_empty()),
                e.attrs.get("arrowhead").filter(|v| !v.is_empty()),
                e.attrs.get("arrowtail").filter(|v| !v.is_empty()),
            );
            crate::common::spline::parse_user_spline(e.attrs.get("pos").unwrap_or_default(), sflag, eflag)
                .map(|list| crate::cgraph::model::Spline {
                    list,
                    // C: `new_spline` zero-fills `spl->bb`; nothing on this
                    // path computes it (splines.c sets it when routing)
                    bb: ((0.0, 0.0), (0.0, 0.0)),
                })
        })
        .collect();
}

/// `neato_init_graph` (neatoinit.c:1174-1184): `Ndim` is the `dim` graph
/// attribute, defaulting to the `dimen` attribute's value, defaulting to 2 —
/// each read through `late_int` (utils.c: strtol, invalid or `> INT_MAX` →
/// default, `< 2` → 2) — then clamped to `MAXDIM` (const.h:160, 10).
fn neato_init_graph_ndim(g: &Graph) -> usize {
    let late_int = |name: &str, default: i64| -> i64 {
        let raw = match g.attr(&[], AttrCat::Graph, name) {
            Some(raw) if !raw.is_empty() => raw,
            _ => return default,
        };
        match c_strtol(raw) {
            // strtol's LONG_MAX saturation is already `> INT_MAX`
            Some(value) if value <= i32::MAX as i64 => value.max(2),
            _ => default,
        }
    };
    let outdim = late_int("dimen", 2);
    let ndim = late_int("dim", outdim);
    const MAXDIM: i64 = 10;
    ndim.clamp(0, MAXDIM) as usize
}

/// `addZ` (neatoinit.c:1304-1316): with `Ndim >= 3` and a *declared* `z`
/// attribute, every node's `z` becomes `POINTS_PER_INCH * ND_pos(n)[2]`,
/// printed with `%lf` — including nodes the layout left unpositioned (their
/// `z` reads `0.000000`, probed). With the default `dim` nothing happens.
fn add_z(g: &mut Graph, ndim: usize, z_points: &[f64]) {
    if ndim < 3 || g.attr_def(&[], AttrCat::Node, "z").is_none() {
        return;
    }
    let ids: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    for id in ids {
        // `%lf` is `%f` at its default precision of 6; the 72 * (v / 72)
        // round-trip mirrors C's arithmetic bit for bit
        let z = 72.0 * (z_points[id] / 72.0);
        g.node_mut(id).attrs.set("z", &fmt_f(z, 6));
    }
}

// ---------------------------------------------------------------- sscanf

/// C `sscanf`'s `%lf`-`,`-`%lf…` grammar over `s`: each `%lf` skips C
/// whitespace and takes a `strtod` prefix; each literal `,` in the format
/// matches exactly that byte; `count` doubles must convert. Returns the
/// converted values (length `count`) when they do.
fn sscanf_doubles(s: &str, count: usize) -> Option<Vec<f64>> {
    let mut values = Vec::with_capacity(count);
    let mut rest = s;
    for i in 0..count {
        if i > 0 {
            rest = rest.strip_prefix(',')?;
        }
        let (value, used) = c_strtod(rest)?;
        values.push(value);
        rest = &rest[used..];
    }
    Some(values)
}
