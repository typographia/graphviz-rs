//! Cluster registration on the nop path: `is_a_cluster` (utils.c:704-710),
use crate::cgraph::model::Graph;
pub type Cluster = (Vec<usize>, ((f64, f64), (f64, f64)));
fn is_a_cluster(sub: &Graph) -> bool {
    sub.name()
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("cluster"))
        || crate::common::map_bool(sub.attrs.own.get("cluster").unwrap_or_default())
}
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
fn chk_bb(sub: &Graph) -> Option<((f64, f64), (f64, f64))> {
    let [llx, mut lly, urx, mut ury] = scan_bb(sub.attrs.own.get("bb")?)?;
    if lly > ury {
        std::mem::swap(&mut lly, &mut ury);
    }
    Some(((llx, lly), (urx, ury)))
}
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
