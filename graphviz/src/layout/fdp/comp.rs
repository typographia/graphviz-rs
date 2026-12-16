//! comp.c — the generalized connected components of a derived graph
use super::layout::{Component, DerivedGraph};
use super::{P_PIN, P_SET};
use crate::layout::LayoutFailure;
pub(crate) struct BitArray {
    bits: Vec<bool>,
}
impl BitArray {
    pub fn new(n: usize) -> Self {
        BitArray {
            bits: vec![false; n],
        }
    }
    pub fn get(&self, index: usize) -> bool {
        if index >= self.bits.len() {
            panic!(
                "fdp: bitarray_get: Assertion 'index < self.size_bits' failed (comp.c:70-131 + util/bitarray.h:66; the reference build SIGABRTs here, rc 134)"
            );
        }
        self.bits[index]
    }
    pub fn set(&mut self, index: usize, v: bool) {
        if index >= self.bits.len() {
            panic!(
                "fdp: bitarray_set: Assertion 'index < self.size_bits' failed (comp.c:70-131 + util/bitarray.h:66; the reference build SIGABRTs here, rc 134)"
            );
        }
        self.bits[index] = v;
    }
}
fn dfs(dg: &DerivedGraph, n: usize, out: &mut Vec<usize>, marks: &mut BitArray) {
    marks.set(dg.dn[n].id as usize, true);
    out.push(n);
    for e in dg.edges_of(n) {
        let other = if dg.g.edges[e].head == n {
            dg.g.edges[e].tail
        } else {
            dg.g.edges[e].head
        };
        if !marks.get(dg.dn[other].id as usize) {
            dfs(dg, other, out, marks);
        }
    }
}
pub(crate) fn find_ccomp(dg: &mut DerivedGraph, counter: &mut usize) -> (Vec<Component>, bool) {
    let mut c_cnt: usize = 0;
    let mut pinflag = false;
    let ndn = dg
        .dn
        .iter()
        .map(|d| d.id as usize + 1)
        .max()
        .unwrap_or(0)
        .max(dg.dn.len());
    let mut marks = BitArray::new(ndn);
    let mut comps: Vec<Component> = Vec::new();
    let mut first: Option<usize> = None;
    if !dg.ports.is_empty() {
        let _ = format!("cc{}_{}", dg.g.name, c_cnt + *counter);
        c_cnt += 1;
        first = Some(comps.len());
        comps.push(Component::default());
        let fi = first.unwrap();
        for pp in dg.ports.iter() {
            if marks.get(dg.dn[pp.n].id as usize) {
                continue;
            }
            let mut members = std::mem::take(&mut comps[fi].members);
            dfs(dg, pp.n, &mut members, &mut marks);
            comps[fi].members = members;
        }
    }
    for n in dg.nodes() {
        if marks.get(dg.dn[n].id as usize) {
            continue;
        }
        if dg.dn[n].pinned != P_PIN {
            continue;
        }
        if first.is_none() {
            c_cnt += 1;
            first = Some(comps.len());
            comps.push(Component::default());
        }
        pinflag = true;
        let fi = first.unwrap();
        let mut members = std::mem::take(&mut comps[fi].members);
        dfs(dg, n, &mut members, &mut marks);
        comps[fi].members = members;
    }
    if let Some(fi) = first {
        node_induce(dg, &mut comps[fi]);
    }
    for n in dg.nodes() {
        if marks.get(dg.dn[n].id as usize) {
            continue;
        }
        c_cnt += 1;
        let mut members = Vec::new();
        dfs(dg, n, &mut members, &mut marks);
        let mut comp = Component {
            members,
            edges: Vec::new(),
        };
        node_induce(dg, &mut comp);
        comps.push(comp);
    }
    *counter += c_cnt;
    let mut c2 = c_cnt;
    for c in comps.iter_mut() {
        c.members.sort_unstable();
        c2 -= 1;
    }
    if c2 != 0 {
        panic!("fdp: findCComp's assert(c_cnt == 0) failed (comp.c:131)");
    }
    (comps, pinflag)
}
fn node_induce(dg: &DerivedGraph, comp: &mut Component) {
    comp.edges.clear();
    let set: crate::common::fxhash::FxHashSet<usize> = comp.members.iter().copied().collect();
    for &n in comp.members.iter() {
        for e in dg.out_edges(n) {
            let he = dg.g.edges[e].head;
            if set.contains(&he) {
                comp.edges.push(e);
            }
        }
    }
}
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _pin_ints() -> (u8, u8) {
    (P_SET, P_PIN)
}
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _f() -> Option<LayoutFailure> {
    None
}
