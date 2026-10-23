//! Cluster registration on the nop path: `is_a_cluster` (utils.c:704-710),
//! `chkBB` (neatoinit.c:409-433) and the `dfs`/`nop_init_graphs` walk
//! (neatoinit.c:448-495).  A subgraph registers in its parent's `GD_clust`
//! when its name starts with `cluster` (case-insensitive, 7 chars) or its
//! `cluster` attribute is true, **and** its own `bb` attribute parses as four
//! doubles; a non-cluster (or `bb`-less) subgraph is transparent and its own
//! subgraphs attach to the same parent.
//!
//! Engine-reachable because `layout::nop` needs the registered list for
//! `do_graph_label`'s per-cluster font-metrics notice (neatoinit.c:441-444,
//! `:489-491`) before `render` sees the graph.

use crate::cgraph::model::Graph;

/// A registered cluster: the model path and the declared `bb` (points).
pub type Cluster = (Vec<usize>, ((f64, f64), (f64, f64)));

/// `is_a_cluster` (utils.c:704-710): the name starts with `cluster`
/// (case-insensitive `strncasecmp`) or the `cluster` attribute is true.
/// `agget(subg, "cluster")` is the subgraph's own snapshot value.
fn is_a_cluster(sub: &Graph) -> bool {
    sub.name
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("cluster"))
        || crate::common::map_bool(sub.attrs.own.get("cluster").unwrap_or_default())
}

/// `sscanf(s, "%lf,%lf,%lf,%lf")` — the literal commas are matched without
/// skipping whitespace, so `"1 , 2, 3, 4"` converts only once and fails.
fn scan_bb(s: &str) -> Option<[f64; 4]> {
    let mut vals = [0.0f64; 4];
    let mut i = 0usize;
    for (k, slot) in vals.iter_mut().enumerate() {
        if k > 0 {
            if s.as_bytes().get(i) != Some(&b',') {
                return None;
            }
            i += 1;
        }
        let (v, n) = crate::common::strconv::c_strtod(&s[i..])?;
        if n == 0 {
            return None;
        }
        *slot = v;
        i += n;
    }
    Some(vals)
}

/// `chkBB` (neatoinit.c:412-433): a parseable `bb` of the subgraph's own
/// value; a LL.y above UR.y is normalized (the `-y` form).
fn chk_bb(sub: &Graph) -> Option<((f64, f64), (f64, f64))> {
    let [llx, mut lly, urx, mut ury] = scan_bb(sub.attrs.own.get("bb")?)?;
    if lly > ury {
        std::mem::swap(&mut lly, &mut ury);
    }
    Some(((llx, lly), (urx, ury)))
}

/// The registered clusters in `GD_clust` preorder (`dfs`, neatoinit.c:448-475).
pub fn registered(g: &Graph) -> Vec<Cluster> {
    fn walk(g: &Graph, path: &[usize], out: &mut Vec<Cluster>) {
        for (i, sub) in g.subgraph(path).subgraphs.iter().enumerate() {
            let mut child = path.to_vec();
            child.push(i);
            match if is_a_cluster(sub) { chk_bb(sub) } else { None } {
                Some(bb) => {
                    out.push((child.clone(), bb));
                    walk(g, &child, out);
                }
                None => walk(g, &child, out),
            }
        }
    }
    let mut out = Vec::new();
    walk(g, &[], &mut out);
    out
}
