//! The neato family's state tables + the init half of `lib/neatogen`
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::strconv::{c_strtod, c_strtol};
use crate::layout::neato::kk::KkTables;
use crate::layout::{DiagLevel, Diagnostics};
pub const MAXDIM: i64 = 10;
pub const MAXDIM_USIZE: usize = 10;
pub const SPRING_COEFF: f64 = 1.0;
use std::cell::Cell;
thread_local! { static PSINPUTSCALE: Cell<f64> = const { Cell::new(0.0) };
static REDUCE: Cell<bool> = const { Cell::new(false) }; }
pub fn psinputscale() -> f64 {
    PSINPUTSCALE.with(|c| c.get())
}
pub fn set_psinputscale(v: f64) {
    PSINPUTSCALE.with(|c| c.set(v));
}
pub fn reduce() -> bool {
    REDUCE.with(|c| c.get())
}
pub fn set_reduce(v: bool) {
    REDUCE.with(|c| c.set(v));
}
pub fn get_inputscale(g: &Graph) -> f64 {
    let ps = psinputscale();
    if ps > 0.0 {
        return ps;
    }
    let d = late_double_graph(g, "inputscale", -1.0, 0.0);
    if d == 0.0 {
        crate::common::shape::POINTS_PER_INCH
    } else {
        d
    }
}
pub fn late_double_graph(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
pub const DFLT_ITERATIONS: i32 = 200;
pub const DFLT_TOLERANCE: f64 = 1e-4;
pub const P_SET: u8 = 1;
pub const P_FIX: u8 = 2;
pub const P_PIN: u8 = 3;
pub const MODE_KK: i32 = 0;
pub const MODE_MAJOR: i32 = 1;
pub const MODE_HIER: i32 = 2;
pub const MODE_IPSEP: i32 = 3;
pub const MODE_SGD: i32 = 4;
pub const MODE_FORCEATLAS2: i32 = 5;
pub const MODE_LINLOG: i32 = 6;
pub const MODE_TREE: i32 = 7;
pub const MODE_GRID: i32 = 8;
pub const MODE_SEQUENCE: i32 = 9;
pub const MODE_ELK_BOX: i32 = 10;
pub const MODE_ELK_FIXED: i32 = 11;
pub const MODE_ELK_RANDOM: i32 = 12;
pub const MODE_ELK_SPORE_OVERLAP: i32 = 13;
pub const MODE_ELK_SPORE_COMPACTION: i32 = 14;
pub const MODE_ELK_RECTANGLE_PACKING: i32 = 15;
pub const MODE_ELK_FORCE: i32 = 16;
pub const MODE_ELK_RADIAL: i32 = 17;
pub const MODE_ELK_MRTREE: i32 = 18;
pub const MODE_TALA: i32 = 19;
pub const MODE_SEQUENCE2: i32 = 20;
pub const MODE_D2_PORTS: i32 = 21;
pub const MODE_NEAR: i32 = 22;
pub const MODE_PIVOT_MDS: i32 = 23;
pub const MODE_MAXENT_STRESS: i32 = 24;
pub const MODE_RADIAL_TREE: i32 = 25;
pub const MODE_STRIP_TREEMAP: i32 = 26;
pub const MODE_FM3: i32 = 27;
pub const MODE_ELK_LAYERED: i32 = 28;
pub const MODE_ELK_STRESS: i32 = 30;
pub const MODE_DAGRE: i32 = 29;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitKind {
    Self_,
    Regular,
    Random,
}
pub fn is_fixed(pinned: u8) -> bool {
    pinned > P_SET
}
pub const MODEL_SHORTPATH: i32 = 0;
pub const MODEL_CIRCUIT: i32 = 1;
pub const MODEL_SUBSET: i32 = 2;
pub const MODEL_MDS: i32 = 3;
pub use crate::common::spline::{
    EDGETYPE_COMPOUND, EDGETYPE_CURVED, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
pub fn neato_init_graph(g: &Graph) -> (usize, usize, u16) {
    let edge_type = set_edge_type(g, EDGETYPE_LINE);
    let late_int = |name: &str, default: i64| -> i64 {
        let raw = match g.attr(&[], AttrCat::Graph, name) {
            Some(raw) if !raw.is_empty() => raw,
            _ => return default,
        };
        match c_strtol(raw) {
            Some(value) if value <= i32::MAX as i64 => value.max(2),
            _ => default,
        }
    };
    let outdim = late_int("dimen", 2);
    let ndim = late_int("dim", outdim).min(MAXDIM) as usize;
    let odim = outdim.min(ndim as i64) as usize;
    (ndim, odim, edge_type)
}
pub fn set_edge_type(g: &Graph, default_value: u16) -> u16 {
    let Some(s) = g.attr(&[], AttrCat::Graph, "splines") else {
        return default_value;
    };
    let et = if s.is_empty() {
        EDGETYPE_NONE
    } else if s.as_bytes()[0] == b'0' {
        EDGETYPE_LINE
    } else if s.as_bytes()[0].is_ascii_digit() {
        EDGETYPE_SPLINE
    } else if eq_ignore_ascii_case(s, "curved") {
        EDGETYPE_CURVED
    } else if eq_ignore_ascii_case(s, "compound") {
        EDGETYPE_COMPOUND
    } else if eq_ignore_ascii_case(s, "false") {
        EDGETYPE_LINE
    } else if eq_ignore_ascii_case(s, "line") {
        EDGETYPE_LINE
    } else if eq_ignore_ascii_case(s, "none") {
        EDGETYPE_NONE
    } else if eq_ignore_ascii_case(s, "no") {
        EDGETYPE_LINE
    } else if eq_ignore_ascii_case(s, "ortho") {
        EDGETYPE_ORTHO
    } else if eq_ignore_ascii_case(s, "polyline") {
        EDGETYPE_PLINE
    } else if eq_ignore_ascii_case(s, "spline") {
        EDGETYPE_SPLINE
    } else if eq_ignore_ascii_case(s, "true") {
        EDGETYPE_SPLINE
    } else if eq_ignore_ascii_case(s, "yes") {
        EDGETYPE_SPLINE
    } else {
        crate::common::warn_stderr(&format!("Unknown \"splines\" value: \"{s}\" - ignored\n"));
        default_value
    };
    et
}
fn eq_ignore_ascii_case(s: &str, spelling: &str) -> bool {
    s.eq_ignore_ascii_case(spelling)
}
pub enum UserPos {
    Absent,
    Parsed {
        pos: [f64; 2],
        z: f64,
        #[allow(dead_code, reason = "W5's pin store producer; nop drops it today")]
        pin: u8,
    },
    Error {
        name: String,
        raw: String,
    },
}
pub fn user_pos(
    g: &Graph,
    id: NodeId,
    ndim: usize,
    psinputscale: f64,
    n_g: usize,
    rng: &mut crate::common::rng::Lcg48,
) -> UserPos {
    let node = g.node(id);
    let raw = node.attrs.get("pos").unwrap_or_default();
    if raw.is_empty() {
        return UserPos::Absent;
    }
    let divide = |v: f64| {
        if psinputscale > 0.0 {
            v / psinputscale
        } else {
            v
        }
    };
    let parsed = if ndim >= 3 {
        sscanf_doubles(raw, 3)
    } else {
        None
    };
    let Some(values) = parsed.or_else(|| sscanf_doubles(raw, 2)) else {
        return UserPos::Error {
            name: node.name.clone(),
            raw: raw.to_string(),
        };
    };
    let mut pin = P_SET;
    let trailing_bang = trailing_char_after_double(raw, values.len());
    if trailing_bang || mapbool_pin(g, id) {
        pin = P_PIN;
    }
    let mut z = 0.0;
    if values.len() > 2 {
        z = divide(values[2]);
        if ndim > 3 {
            for _ in 3..ndim {
                rng.next_f64();
            }
        }
    } else if ndim > 2 {
        let parsed_z = g
            .attr_def(&[], AttrCat::Node, "z")
            .and_then(|_| g.node(id).attrs.get("z"))
            .and_then(c_strtod)
            .map(|(v, _)| v);
        match parsed_z {
            Some(zv) => {
                z = divide(zv);
                if ndim > 3 {
                    for _ in 3..ndim {
                        rng.next_f64();
                    }
                }
            }
            None => {
                z = n_g as f64 * rng.next_f64();
                for _ in 3..ndim {
                    rng.next_f64();
                }
            }
        }
    }
    UserPos::Parsed {
        pos: [values[0], values[1]],
        z,
        pin,
    }
}
fn trailing_char_after_double(s: &str, count: usize) -> bool {
    let mut rest = s;
    for i in 0..count {
        if i > 0 {
            match rest.strip_prefix(',') {
                Some(r) => rest = r,
                None => return false,
            }
        }
        let Some((_, used)) = c_strtod(rest) else {
            return false;
        };
        rest = &rest[used..];
    }
    rest.as_bytes().first() == Some(&b'!')
}
fn mapbool_pin(g: &Graph, id: NodeId) -> bool {
    if g.attr_def(&[], AttrCat::Node, "pin").is_none() {
        return false;
    }
    let raw = g.node(id).attrs.get("pin").unwrap_or("");
    crate::layout::mapbool(raw)
}
pub(crate) fn sscanf_doubles(s: &str, count: usize) -> Option<Vec<f64>> {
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
pub(crate) fn add_z(g: &mut Graph, ndim: usize, z_points: &[f64]) {
    if ndim < 3 || g.attr_def(&[], AttrCat::Node, "z").is_none() {
        return;
    }
    let ids: Vec<usize> = g.iter_nodes().map_collect(|(id, _)| id);
    for id in ids {
        let z = crate::common::shape::POINTS_PER_INCH * z_points[id];
        g.node_mut(id)
            .attrs
            .set("z", &crate::render::fmt::fmt_f(z, 6));
    }
}
pub fn edge_factor(g: &Graph, e: usize) -> f64 {
    late_double_edge(g, e, "weight", 1.0, 1.0)
}
fn late_double_edge(g: &Graph, e: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edges[e].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
pub fn len_attr(g: &Graph, e: usize, lenx_present: bool) -> (f64, i32) {
    if !lenx_present {
        return (0.0, 1);
    }
    let s = g.edges[e].attrs.get("len").unwrap_or("");
    if s.is_empty() {
        return (0.0, 1);
    }
    match c_strtod(s) {
        Some((v, _)) if v <= 0.0 => (v, 2),
        Some((v, _)) => (v, 0),
        None => (0.0, 2),
    }
}
pub fn scan_graph_mode(
    g: &mut Graph,
    st: &mut NeatoState,
    mode: i32,
    diag: &mut Diagnostics,
) -> (usize, f64) {
    let n_v = g.iter_nodes().count();
    let lenx_present = g.attr_def(&[], AttrCat::Edge, "len").is_some();
    match mode {
        MODE_KK => {
            st.epsilon = 0.0001 * n_v as f64;
            getdouble(g, "epsilon", &mut st.epsilon);
            st.damping = match g.attr(&[], AttrCat::Graph, "Damping") {
                Some(s) => c_strtod(s).map(|(v, _)| v).unwrap_or(0.0),
                None => 0.99,
            };
        }
        MODE_SGD => {
            st.epsilon = 0.01;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
        _ => {
            st.epsilon = DFLT_TOLERANCE;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
    }
    let mut total_len = 0.0f64;
    let dfltlen = 1.0;
    st.edge_dist = vec![0.0; g.edges.len()];
    for (nid, _) in g.iter_nodes() {
        for ei in 0..g.edges.len() {
            if g.edges[ei].tail != nid {
                continue;
            }
            let (mut len, err) = len_attr(g, ei, lenx_present);
            if err == 2 {
                let raw = g.edges[ei].attrs.get("len").unwrap_or("");
                diag.record(DiagLevel::Warn, format!("bad edge len \"{raw}\""));
                diag.record_prev(&format!(
                    " in {} - setting to {}\n",
                    g.name,
                    crate::render::fmt::fmt_f(dfltlen, 2)
                ));
                len = dfltlen;
            } else if err == 1 {
                len = dfltlen;
            }
            st.edge_dist[ei] = len;
            total_len += len;
        }
    }
    st.initial_dist = match g.attr(&[], AttrCat::Graph, "defaultdist") {
        Some(s) if !s.is_empty() => {
            let v = c_strtod(s).map(|(x, _)| x).unwrap_or(0.0);
            st.epsilon.max(v)
        }
        _ => {
            total_len
                / (if g.edges.is_empty() {
                    1.0
                } else {
                    g.edges.len() as f64
                })
                * (n_v as f64).sqrt()
                + 1.0
        }
    };
    (n_v, total_len)
}
fn getdouble(g: &Graph, name: &str, into: &mut f64) {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return;
    }
    if let Some(raw) = g.attr(&[], AttrCat::Graph, name) {
        if !raw.is_empty() {
            if let Some((v, _)) = c_strtod(raw) {
                *into = v;
            }
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct VtxData {
    pub edges: Vec<i32>,
    pub ewgts: Option<Vec<f32>>,
    pub eweights: Option<Vec<f32>>,
    pub edists: Option<Vec<i8>>,
}
pub fn make_graph_data(g: &Graph, st: &NeatoState, mode: i32, model: i32) -> (Vec<VtxData>, usize) {
    let nv = g.iter_nodes().count();
    let have_len: bool;
    let have_wt: bool;
    if model != MODEL_SUBSET {
        have_len = g.attr_def(&[], AttrCat::Edge, "len").is_some();
        have_wt = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    } else {
        have_len = false;
        have_wt = false;
    }
    let have_dir = mode == MODE_HIER || mode == MODE_IPSEP;
    let mut pm: crate::common::ordered::OrderedMap<(i32, i32), usize> =
        crate::common::ordered::OrderedMap::new();
    let mut graph: Vec<VtxData> = Vec::with_capacity(nv);
    let mut ne = 0usize;
    for (i, node_id) in g.iter_nodes().map(|(id, _)| id).enumerate() {
        let _ = node_id;
        pm.clear();
        let mut row = VtxData::default();
        row.edges = vec![0];
        if have_len || have_dir {
            row.ewgts = Some(vec![0.0]);
        }
        if have_wt {
            row.eweights = Some(vec![0.0]);
        }
        if have_dir {
            row.edists = Some(vec![0]);
        }
        let mut j = 1usize;
        let mut walked: Vec<(usize, bool)> = Vec::new();
        for (ei, e) in g.edges.iter().enumerate() {
            if e.tail == node_id {
                walked.push((ei, true));
            }
        }
        for (ei, e) in g.edges.iter().enumerate() {
            if e.head == node_id && e.tail != node_id {
                walked.push((ei, false));
            }
        }
        for (ei, is_out) in walked {
            let e = &g.edges[ei];
            if e.head == e.tail {
                continue;
            }
            let (mut a, mut b) = (e.tail as i32, e.head as i32);
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            let idx = match pm.get(&(a, b)) {
                Some(seen) => *seen,
                None => {
                    pm.insert((a, b), j);
                    j
                }
            };
            let other = if is_out { e.head } else { e.tail };
            let factor = edge_factor(g, ei);
            let dist = st.edge_dist.get(ei).copied().unwrap_or(1.0);
            if idx != j {
                if have_wt {
                    row.eweights.as_mut().expect("haveWt")[idx] += factor as f32;
                }
                if have_len {
                    let w = row.ewgts.as_mut().expect("haveLen");
                    w[idx] = w[idx].max(dist as f32);
                }
            } else {
                ne += 1;
                j += 1;
                row.edges.push(other as i32);
                if have_wt {
                    row.eweights.as_mut().expect("haveWt").push(factor as f32);
                }
                if have_len {
                    row.ewgts.as_mut().expect("haveLen").push(dist as f32);
                } else if have_dir {
                    row.ewgts.as_mut().expect("haveDir").push(1.0);
                }
                if have_dir {
                    let d = g.edges[ei].attrs.get("dir").unwrap_or("");
                    let tag = if d.starts_with("none") {
                        0i8
                    } else if node_id == e.head {
                        1i8
                    } else {
                        -1i8
                    };
                    row.edists.as_mut().expect("haveDir").push(tag);
                }
            }
        }
        row.edges[0] = i as i32;
        graph.push(row);
    }
    if have_dir {
        acyclic(&mut graph, mode);
    }
    ne /= 2;
    (graph, ne)
}
#[derive(Debug, Default)]
pub struct NeatoState {
    pub ndim: usize,
    pub odim: usize,
    pub psinputscale: f64,
    pub epsilon: f64,
    pub maxiter: i32,
    pub reduce: bool,
    pub damping: f64,
    pub initial_dist: f64,
    pub edge_type: u16,
    pub pins: Vec<u8>,
    pub edge_dist: Vec<f64>,
}
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub path: Vec<usize>,
    pub root_edges: Vec<usize>,
}
impl Scope {
    pub fn root(g: &Graph) -> Scope {
        Scope {
            path: Vec::new(),
            root_edges: (0..g.edges.len()).collect_vec(),
        }
    }
    pub fn refresh(&mut self, g: &Graph) {
        if self.path.is_empty() {
            self.root_edges = (0..g.edges.len()).collect_vec();
            return;
        }
        let mut by_key: crate::common::ordered::OrderedMap<(usize, usize, &str), usize> =
            crate::common::ordered::OrderedMap::new();
        for (i, e) in g.edges.iter().enumerate() {
            by_key.insert((e.tail, e.head, e.key.as_str()), i);
        }
        self.root_edges = g
            .subgraph(&self.path)
            .edges
            .iter()
            .filter_map_collect(|e| by_key.get(&(e.tail, e.head, e.key.as_str())).copied());
    }
    pub fn nodes(&self, g: &Graph) -> Vec<NodeId> {
        g.iter_local_nodes(&self.path).map_collect(|(id, _)| id)
    }
    pub fn out_edges(&self, g: &Graph, n: NodeId) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .root_edges
            .iter()
            .copied()
            .filter_collect(|&e| g.edges[e].tail == n);
        crate::common::sort::sort_by_key(&mut v, &mut |&e| (g.edges[e].head, e));
        v
    }
    pub fn in_edges(&self, g: &Graph, n: NodeId) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .root_edges
            .iter()
            .copied()
            .filter_collect(|&e| g.edges[e].head == n && g.edges[e].tail != n);
        crate::common::sort::sort_by_key(&mut v, &mut |&e| (g.edges[e].tail, e));
        v
    }
    pub fn edges_of(&self, g: &Graph, n: NodeId) -> Vec<usize> {
        let mut v = self.out_edges(g, n);
        v.extend(self.in_edges(g, n));
        v
    }
}
pub fn degree_kind(g: &Graph, scope: &Scope, n: NodeId) -> (i32, Option<NodeId>) {
    let mut deg = 0;
    let mut other: Option<NodeId> = None;
    for e in scope.edges_of(g, n) {
        let (t, h) = (g.edges[e].tail, g.edges[e].head);
        if t == h {
            continue;
        }
        if deg == 1 {
            if (t == n && Some(h) == other) || (Some(t) == other && h == n) {
                continue;
            }
            return (2, other);
        } else {
            other = Some(if t == n { h } else { t });
            deg += 1;
        }
    }
    (deg, other)
}
pub fn prune(g: &mut Graph, scope: &mut Scope, mut np: Option<NodeId>, next: NodeId) -> NodeId {
    let mut next = next;
    while let Some(cur) = np {
        let (deg, other) = degree_kind(g, scope, cur);
        if deg == 0 {
            if next == cur {
                next = next_in_scope(g, scope, cur);
            }
            g.delete_node_everywhere(cur);
            scope.refresh(g);
            np = None;
        } else if deg == 1 {
            if next == cur {
                next = next_in_scope(g, scope, cur);
            }
            g.delete_node_everywhere(cur);
            scope.refresh(g);
            np = other;
        } else {
            np = None;
        }
    }
    next
}
fn next_in_scope(g: &Graph, scope: &Scope, cur: NodeId) -> NodeId {
    let nodes = scope.nodes(g);
    let pos = nodes
        .iter()
        .position(|&x| x == cur)
        .expect("cursor in scope");
    match nodes.get(pos + 1) {
        Some(&n) => n,
        None => cur,
    }
}
pub struct ScanOut {
    pub n_v: usize,
    pub nlist: Vec<NodeId>,
    pub edge_dist: Vec<f64>,
    pub pins: Vec<u8>,
    pub kk: Option<KkTables>,
}
pub fn scan_graph_mode_scoped(
    g: &mut Graph,
    scope: &mut Scope,
    st: &mut NeatoState,
    mode: i32,
    ndim: usize,
    diag: &mut Diagnostics,
) -> ScanOut {
    if reduce() {
        let nodes = scope.nodes(g);
        for &np in &nodes {
            let still_there = g.subgraph(&scope.path).nodes.contains_key(&g.node_key(np));
            if !still_there {
                continue;
            }
            let (deg, other) = degree_kind(g, scope, np);
            if deg == 0 {
                g.delete_node_everywhere(np);
                scope.refresh(g);
            } else if deg == 1 {
                g.delete_node_everywhere(np);
                scope.refresh(g);
                let next = scope
                    .nodes(g)
                    .iter()
                    .copied()
                    .find(|&x| x != np)
                    .unwrap_or(np);
                let _ = prune(g, scope, other, next);
            }
        }
        scope.refresh(g);
        let _ = &nodes;
    }
    let n_v = g.iter_local_nodes(&scope.path).count();
    let nodes = scope.nodes(g);
    st.edge_dist = vec![0.0; g.edges.len()];
    let mut edge_dist = vec![0.0f64; g.edges.len()];
    match mode {
        MODE_KK => {
            st.epsilon = 0.0001 * n_v as f64;
            getdouble(g, "epsilon", &mut st.epsilon);
            st.damping = match g.attr(&[], AttrCat::Graph, "Damping") {
                Some(s) => c_strtod(s).map(|(v, _)| v).unwrap_or(0.0),
                None => 0.99,
            };
        }
        MODE_SGD => {
            st.epsilon = 0.01;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
        _ => {
            st.epsilon = DFLT_TOLERANCE;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
    }
    let lenx_present = g.attr_def(&[], AttrCat::Edge, "len").is_some();
    let mut total_len = 0.0f64;
    let dfltlen = 1.0;
    for (i, &np) in nodes.iter().enumerate() {
        for ei in scope.out_edges(g, np) {
            let (mut len, err) = len_attr(g, ei, lenx_present);
            if err == 2 {
                let raw = g.edges[ei].attrs.get("len").unwrap_or("");
                diag.record(DiagLevel::Warn, format!("bad edge len \"{raw}\""));
                diag.record_prev(&format!(
                    " in {} - setting to {}\n",
                    scope_graph_display_name(g, scope),
                    crate::render::fmt::fmt_f(dfltlen, 2)
                ));
                len = dfltlen;
            } else if err == 1 {
                len = dfltlen;
            }
            edge_dist[ei] = len;
            total_len += len;
        }
        let _ = i;
    }
    let n_e = scope_root_edge_count(g, scope);
    st.initial_dist = match g.attr(&[], AttrCat::Graph, "defaultdist") {
        Some(s) if !s.is_empty() => {
            let v = c_strtod(s).map(|(x, _)| x).unwrap_or(0.0);
            st.epsilon.max(v)
        }
        _ => total_len / (if n_e > 0 { n_e as f64 } else { 1.0 }) * (n_v as f64).sqrt() + 1.0,
    };
    let kk = if mode == MODE_KK {
        Some(KkTables::new(n_v, ndim, st.initial_dist))
    } else {
        None
    };
    ScanOut {
        n_v,
        nlist: nodes,
        edge_dist,
        pins: Vec::new(),
        kk,
    }
}
fn scope_root_edge_count(_g: &Graph, scope: &Scope) -> usize {
    scope.root_edges.len()
}
pub fn scope_graph_display_name(g: &Graph, scope: &Scope) -> String {
    if scope.path.is_empty() {
        graph_name(g)
    } else {
        g.subgraph(&scope.path).name.clone()
    }
}
pub fn graph_name(g: &Graph) -> String {
    if g.name.is_empty() {
        "%1".to_string()
    } else {
        g.name.clone()
    }
}
pub fn make_graph_data_scoped(
    g: &Graph,
    scope: &Scope,
    st: &NeatoState,
    mode: i32,
    model: i32,
) -> (Vec<VtxData>, usize) {
    let nodes = scope.nodes(g);
    let id_of: crate::common::ordered::OrderedMap<usize, usize> =
        nodes.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let nv = nodes.len();
    let have_len: bool;
    let have_wt: bool;
    if model != MODEL_SUBSET {
        have_len = g.attr_def(&[], AttrCat::Edge, "len").is_some();
        have_wt = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    } else {
        have_len = false;
        have_wt = false;
    }
    let have_dir = mode == MODE_HIER || mode == MODE_IPSEP;
    let mut pm: crate::common::ordered::OrderedMap<(i32, i32), usize> =
        crate::common::ordered::OrderedMap::new();
    let mut graph: Vec<VtxData> = Vec::with_capacity(nv);
    let mut ne = 0usize;
    for (i, &node_id) in nodes.iter().enumerate() {
        pm.clear();
        let mut row = VtxData::default();
        row.edges = vec![0];
        if have_len || have_dir {
            row.ewgts = Some(vec![0.0]);
        }
        if have_dir {
            row.edists = Some(vec![0]);
        }
        let mut j = 1usize;
        for ei in scope.edges_of(g, node_id) {
            let e = &g.edges[ei];
            if e.head == e.tail {
                continue;
            }
            let (ta, ha) = (
                *id_of.get(&e.tail).expect("edge endpoint in scope"),
                *id_of.get(&e.head).expect("edge endpoint in scope"),
            );
            let (mut a, mut b) = (ta as i32, ha as i32);
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            let idx = match pm.get(&(a, b)) {
                Some(seen) => *seen,
                None => {
                    pm.insert((a, b), j);
                    j
                }
            };
            let other = if e.tail == node_id { ha } else { ta };
            let dist = st.edge_dist.get(ei).copied().unwrap_or(1.0);
            if idx != j {
                if have_wt {
                    let _ = 0;
                }
                if have_len {
                    let w = row.ewgts.as_mut().expect("haveLen");
                    w[idx] = w[idx].max(dist as f32);
                }
            } else {
                ne += 1;
                j += 1;
                row.edges.push(other as i32);
                if have_len {
                    row.ewgts.as_mut().expect("haveLen").push(dist as f32);
                } else if have_dir {
                    row.ewgts.as_mut().expect("haveDir").push(1.0);
                }
                if have_dir {
                    let d = g.edges[ei].attrs.get("dir").unwrap_or("");
                    let tag = if d.starts_with("none") {
                        0i8
                    } else if node_id == e.head {
                        1i8
                    } else {
                        -1i8
                    };
                    row.edists.as_mut().expect("haveDir").push(tag);
                }
            }
        }
        row.edges[0] = i as i32;
        graph.push(row);
    }
    if have_dir {
        acyclic(&mut graph, mode);
    }
    ne /= 2;
    (graph, ne)
}
fn acyclic(graph: &mut [VtxData], mode: i32) {
    let n = graph.len();
    let mut mark = vec![false; n];
    let mut onstack = vec![false; n];
    for i in 0..n {
        if mark[i] {
            continue;
        }
        dfs_cycle(graph, i, mode, &mut mark, &mut onstack);
    }
}
fn dfs_cycle(graph: &mut [VtxData], i: usize, mode: i32, mark: &mut [bool], onstack: &mut [bool]) {
    let x: i8 = if mode == MODE_IPSEP { -1 } else { 1 };
    mark[i] = true;
    onstack[i] = true;
    let mut e = 1usize;
    while e < graph[i].edges.len() {
        if graph[i].edists.as_ref().expect("haveDir")[e] == 1 {
            e += 1;
            continue;
        }
        let j = graph[i].edges[e] as usize;
        if onstack[j] {
            graph[i].edists.as_mut().expect("haveDir")[e] = x;
            let f = (1..graph[j].edges.len())
                .find(|&f| graph[j].edges[f] as usize == i)
                .expect("dfsCycle: mirror edge");
            graph[j].edists.as_mut().expect("haveDir")[f] = -1;
        } else if !mark[j] {
            dfs_cycle(graph, j, mode, mark, onstack);
        }
        e += 1;
    }
    onstack[i] = false;
}
use crate::common::iter::IteratorExt as _;
