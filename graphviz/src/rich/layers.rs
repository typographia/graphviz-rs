//! C's graph layers (emit.c:932-1188).
//!
//! A layer is an *emit* filter, not a layout input: the engines place every
//! object exactly once and `layers`/`layerselect`/`layer` only decide which
//! objects each output page shows and how the page is wrapped.  The C flow is
//!
//! * `init_layering` (emit.c:1093-1117) — `parse_layers` splits the `layers`
//!   attribute on every character of `layersep` (default ":\t "), then
//!   `parse_layerselect` resolves `layerselect` against that list;
//! * `firstlayer`/`validlayer`/`nextlayer` (emit.c:1125-1168) — the emit walk
//!   runs once per selected layer, and a device without
//!   `GVDEVICE_DOES_LAYERS` is warned and collapsed to a single page;
//! * `node_in_layer`/`edge_in_layer`/`clust_in_layer` (emit.c:1585-1635) —
//!   the per-object filter, driven by the object's own `layer` attribute;
//! * `layerPagePrefix` (emit.c:196-205) — every object id on a layer past the
//!   first gets a `"<layer>_"` prefix.
//!
//! The port mirrors all four.  Only svg, svgz, svg_inline and pov declare
//! `GVDEVICE_DOES_LAYERS` (gvrender_core_svg.c:817,824; gvrender_core_pov.c:
//! 735); the rest warn and print one page, which is what C does.

use crate::cgraph::model::{AttrCat, Graph, NodeId};

/// `DEFAULT_LAYERSEP` (const.h:82) — a *set* of characters, so "a b", "a:b"
/// and "a\tb" all split.
pub const DEFAULT_LAYERSEP: &str = ":\t ";
/// `DEFAULT_LAYERLISTSEP` (const.h:83).
pub const DEFAULT_LAYERLISTSEP: &str = ",";

/// `gvc->layerIDs` / `gvc->numLayers` / `gvc->layerlist`.
#[derive(Clone, Debug)]
pub struct Layers {
    /// `layerIDs`: `ids[0]` is C's NULL slot (the inferred unnamed layer),
    /// `ids[i]` names layer `i` — so `ids.len() == num + 1`.
    pub ids: Vec<String>,
    /// `gvc->numLayers` — the token count of `layers` (0 for an empty string).
    pub num: usize,
    /// `gvc->layerlist`: the 1-based layer numbers `layerselect` picked, in
    /// ascending order.  `None` when the attribute is absent, empty, or
    /// matches nothing (C warns and ignores it in the last case).
    pub selected: Option<Vec<usize>>,
    /// `gvc->layerDelims` / `gvc->layerListDelims`, resolved once so the
    /// filters do not re-read the attributes.
    delims: String,
    list_delims: String,
}

impl Layers {
    /// `init_layering` (emit.c:1093-1117) without its warnings: the render
    /// pipeline's read.  `Job::render` announces first, so the two messages
    /// `parse_layers`/`parse_layerselect` can print keep C's order (before
    /// `init_job_pagination`'s pagedir warning).
    pub fn parse(graph: &Graph) -> Layers {
        Layers::parse_inner(graph, false)
    }

    /// `init_layering` with its warnings — C runs it once per GVC, before
    /// the job renders.  `-Tjson` owns two GVCs (the xdot clone and the json
    /// job), which is why its two `layerselect` warnings come out before
    /// either "layers not supported" line.
    pub fn announce(graph: &Graph) {
        let _ = Layers::parse_inner(graph, true);
    }

    fn parse_inner(graph: &Graph, warn: bool) -> Layers {
        let delims = graph
            .attr(&[], AttrCat::Graph, "layersep")
            .unwrap_or(DEFAULT_LAYERSEP)
            .to_string();
        let mut list_delims = graph
            .attr(&[], AttrCat::Graph, "layerlistsep")
            .unwrap_or(DEFAULT_LAYERLISTSEP)
            .to_string();
        // parse_layers:1049-1052 — a character shared by both delimiter
        // strings would make the two tokenisers ambiguous, so layerlistsep is
        // dropped with a warning.
        if let Some(c) = delims.chars().find(|c| list_delims.contains(*c)) {
            if warn {
                crate::common::warn_stderr(&format!(
                    "The character '{c}' appears in both the layersep and layerlistsep attributes - layerlistsep ignored.\n"
                ));
            }
            list_delims.clear();
        }
        let Some(raw) = graph.attr(&[], AttrCat::Graph, "layers") else {
            // no `layers`: one implicit layer, and `layerselect` is not even
            // looked at (init_layering's else arm)
            return Layers {
                ids: vec![String::new()],
                num: 1,
                selected: None,
                delims,
                list_delims,
            };
        };
        let mut ids = vec![String::new()];
        ids.extend(
            raw.split(|c: char| delims.contains(c))
                .filter(|t| !t.is_empty())
                .map(str::to_string),
        );
        let num = ids.len() - 1;
        let mut layers = Layers {
            ids,
            num,
            selected: None,
            delims,
            list_delims,
        };
        // init_layering:1106-1108 — only inside the `layers` arm, and only
        // for a non-empty value
        if let Some(spec) = graph
            .attr(&[], AttrCat::Graph, "layerselect")
            .filter(|s| !s.is_empty())
        {
            layers.selected = layers.parse_select(spec, warn);
        }
        layers
    }

    /// `parse_layerselect` (emit.c:1013-1031).
    fn parse_select(&self, spec: &str, warn: bool) -> Option<Vec<usize>> {
        let list: Vec<usize> = (1..=self.num)
            .filter(|&i| self.selected_layer(i, spec))
            .collect();
        if list.is_empty() {
            if warn {
                crate::common::warn_stderr(&format!(
                    "The layerselect attribute \"{spec}\" does not match any layer specifed by the layers attribute - ignored.\n"
                ));
            }
            None
        } else {
            Some(list)
        }
    }

    /// `selectedLayer` (emit.c:957-1001) — `spec` is a list (split on
    /// `layerlistsep`) of single layers or `from-to` ranges (split on
    /// `layersep`).
    pub fn selected_layer(&self, layer_num: usize, spec: &str) -> bool {
        for part in spec
            .split(|c: char| self.list_delims.contains(c))
            .filter(|t| !t.is_empty())
        {
            let mut words = part
                .split(|c: char| self.delims.contains(c))
                .filter(|t| !t.is_empty());
            let Some(w0) = words.next() else { continue };
            match words.next() {
                Some(w1) => {
                    let n0 = self.layer_index(w0, 0);
                    let n1 = self.layer_index(w1, self.num as i64);
                    // the `n0 >= 0 || n1 >= 0` gate is C's: a range with one
                    // unknown end still counts, and -1 then widens the range
                    if n0 >= 0 || n1 >= 0 {
                        let (lo, hi) = if n0 > n1 { (n1, n0) } else { (n0, n1) };
                        if lo <= layer_num as i64 && (layer_num as i64) <= hi {
                            return true;
                        }
                    }
                }
                None => {
                    // `all` maps to the current layer, so it always matches
                    if self.layer_index(w0, layer_num as i64) == layer_num as i64 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `layer_index` (emit.c:942-954): `all`, a natural number, or a name.
    /// `-1` when nothing matches.
    fn layer_index(&self, s: &str, all: i64) -> i64 {
        if s == "all" {
            return all;
        }
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            // is_natural_number (emit.c:932-940) accepts "" too; atoi("") = 0
            return s.parse::<i64>().unwrap_or(0);
        }
        for (i, id) in self.ids.iter().enumerate().skip(1) {
            if id == s {
                return i as i64;
            }
        }
        -1
    }

    /// `numPhysicalLayers` (emit.c:1119-1126): the number of pages the job
    /// wraps in `begin_layer`/`end_layer`.
    pub fn physical(&self) -> usize {
        match &self.selected {
            Some(list) => list.len(),
            None => self.num,
        }
    }
}

/// The emit walk's per-page view: `job->layerNum` plus the layer list it was
/// resolved against.
#[derive(Clone, Copy, Debug)]
pub struct LayerSel<'a> {
    pub layers: &'a Layers,
    /// `job->numLayers` — `firstlayer` may have forced it to 1.
    pub num: usize,
    /// `job->layerNum` — the layer this page draws.
    pub layer_num: usize,
}

impl LayerSel<'_> {
    /// `selectedlayer` (emit.c:994-996).
    pub fn selected(&self, spec: &str) -> bool {
        self.layers.selected_layer(self.layer_num, spec)
    }

    /// `layerPagePrefix` (emit.c:196-205): every object id on a page past the
    /// first is prefixed with `"<layer>_"`.
    pub fn id_prefix(&self) -> Option<String> {
        (self.layer_num > 1).then(|| {
            format!(
                "{}_",
                self.layers.ids.get(self.layer_num).map(String::as_str).unwrap_or("")
            )
        })
    }
}

/// `node_in_layer` (emit.c:1585-1601).
///
/// A node with no `layer` of its own follows its edges: it is drawn on a
/// layer when any incident edge has no `layer` or names that layer, and a
/// node with no edges at all is drawn everywhere.
pub fn node_in_layer(graph: &Graph, id: NodeId, sel: &LayerSel<'_>) -> bool {
    if sel.num <= 1 {
        return true;
    }
    let pn = graph.node(id).attrs.get("layer").unwrap_or("");
    if sel.selected(pn) {
        return true;
    }
    if !pn.is_empty() {
        return false;
    }
    let mut any = false;
    for e in graph.edges.iter().filter(|e| e.tail == id || e.head == id) {
        any = true;
        let pe = e.attrs.get("layer").unwrap_or("");
        if pe.is_empty() || sel.selected(pe) {
            return true;
        }
    }
    !any
}

/// `edge_in_layer` (emit.c:1604-1618).
pub fn edge_in_layer(graph: &Graph, ei: usize, sel: &LayerSel<'_>) -> bool {
    if sel.num <= 1 {
        return true;
    }
    let e = &graph.edges[ei];
    let pe = e.attrs.get("layer").unwrap_or("");
    if sel.selected(pe) {
        return true;
    }
    if !pe.is_empty() {
        return false;
    }
    for n in [e.tail, e.head] {
        let pn = graph.node(n).attrs.get("layer").unwrap_or("");
        if pn.is_empty() || sel.selected(pn) {
            return true;
        }
    }
    false
}

/// `clust_in_layer` (emit.c:1621-1635): a cluster with no `layer` of its own
/// is drawn on a layer when any of its nodes is.
pub fn clust_in_layer(graph: &Graph, path: &[usize], sel: &LayerSel<'_>) -> bool {
    if sel.num <= 1 {
        return true;
    }
    let sg = graph.subgraph(path);
    let pg = graph.attr(path, AttrCat::Graph, "layer").unwrap_or("");
    if sel.selected(pg) {
        return true;
    }
    if !pg.is_empty() {
        return false;
    }
    sg.nodes
        .iter()
        .any(|(_, &id)| node_in_layer(graph, id, sel))
}

/// `firstlayer`/`validlayer`/`nextlayer` (emit.c:1125-1168) for one job.
#[derive(Clone, Debug)]
pub struct Plan {
    /// `job->numLayers` after `firstlayer`'s device adjustment — the bound
    /// the object filters compare against.
    pub num: usize,
    /// The layer numbers the walk visits, in order.  Empty means C emits no
    /// page at all (`validlayer` is false for every layer number).
    pub order: Vec<usize>,
}

/// Resolve the layer walk for a device.
///
/// `has_layers` is `GVDEVICE_DOES_LAYERS` and `lang` the device's
/// `output_langname`, both only used for the "not supported" warning C prints
/// from `firstlayer`.
pub fn plan(layers: &Layers, has_layers: bool, lang: &str) -> Plan {
    let mut num = layers.num;
    let order: Vec<usize> = match &layers.selected {
        Some(list) => {
            if list.len() > 1 && !has_layers {
                warn_unsupported(lang);
                // firstlayer sets list[1] = numLayers + 1, i.e. keeps only
                // the first selected layer; `num` is NOT forced to 1, so the
                // object filters still apply
                vec![list[0]]
            } else {
                list.clone()
            }
        }
        None => {
            if num > 1 && !has_layers {
                warn_unsupported(lang);
                num = 1;
            }
            (1..=num).collect()
        }
    };
    Plan { num, order }
}

/// `agwarningf("layers not supported in %s output\n", job->output_langname)`
/// (emit.c:1141-1143, :1161-1163).
fn warn_unsupported(lang: &str) {
    crate::common::warn_stderr(&format!("layers not supported in {lang} output\n"));
}
