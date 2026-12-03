//! comp.c — the generalized connected components of a derived graph
//! (`dfs` :37-49, `findCComp` :62-134).  Components MERGE every
//! port-bearing and every P_PIN-bearing piece into the FIRST component;
//! the names thread a per-run counter.  The bitarray is the LIVE
//! bounds-checked one: `ND_id` past `agnnodes(dg)` trips the assert
//! (util/bitarray.h:66) — the NameCollisionCrash (PROBE P10, ref rc 134;
//! ruling R1's loud rc-101 abort here).

use super::layout::{Component, DerivedGraph};
use super::{P_PIN, P_SET};
use crate::layout::LayoutFailure;

/// The port's bounds-checked bitarray — `bitarray_t` with its LIVE
/// `assert(index < self.size_bits)` (util/bitarray.h:66).  The trip is a
/// loud named abort (rc 101): the reference SIGABRTs (rc 134) with
/// `bitarray_get: Assertion 'index < self.size_bits'` — the missing byte
/// oracle the test-only pin asserts (ruling R1).
pub(crate) struct BitArray {
    bits: Vec<bool>,
}

impl BitArray {
    pub fn new(n: usize) -> Self {
        BitArray { bits: vec![false; n] }
    }

    /// bitarray_get — the bounds assert is LIVE (util/bitarray.h:66).
    pub fn get(&self, index: usize) -> bool {
        if index >= self.bits.len() {
            panic!(
                "fdp: bitarray_get: Assertion 'index < self.size_bits' failed (comp.c:70-131 + util/bitarray.h:66; the reference build SIGABRTs here, rc 134)"
            );
        }
        self.bits[index]
    }

    /// bitarray_set — the same bounds contract (util/bitarray.h:73-79).
    pub fn set(&mut self, index: usize, v: bool) {
        if index >= self.bits.len() {
            panic!(
                "fdp: bitarray_set: Assertion 'index < self.size_bits' failed (comp.c:70-131 + util/bitarray.h:66; the reference build SIGABRTs here, rc 134)"
            );
        }
        self.bits[index] = v;
    }
}

/// comp.c:37-49 — `dfs`: mark and collect into `out`.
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

/// `findCComp` (comp.c:62-134).  Returns (components in creation order,
/// pinflag).  The port's `counter` threads the per-run cc-name counter
/// (comp.c:120) — the names are never emitted (the components are
/// engine-internal), so only the ORDER and the count matter.
pub(crate) fn find_ccomp(dg: &mut DerivedGraph, counter: &mut usize) -> (Vec<Component>, bool) {
    let mut c_cnt: usize = 0;
    let mut pinflag = false;

    // :70 — the bitarray over agnnodes(dg) — the NameCollisionCrash's
    // bounds (a double-assigned ND_id is exactly agnnodes here)
    let mut marks = BitArray::new(dg.dn.len());

    let mut comps: Vec<Component> = Vec::new();

    // :72-86 — the port-node component (the first one, reused by pins)
    let mut first: Option<usize> = None;
    if !dg.ports.is_empty() {
        // :75-76 — "cc%s_%zu"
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

    // :88-103 — the pinned component (ND_pinned == P_PIN EXACTLY)
    for n in dg.nodes() {
        if marks.get(dg.dn[n].id as usize) {
            continue;
        }
        if dg.dn[n].pinned != P_PIN {
            continue;
        }
        if first.is_none() {
            // :96-99 — "cc%s_%zu" (the same first component)
            let _ = format!("cc{}_{}", dg.g.name, c_cnt + *counter);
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

    // :104-105 — graphviz_node_induce(subg, NULL): the first component's
    // edge set
    if let Some(fi) = first {
        node_induce(dg, &mut comps[fi]);
    }

    // :107-117 — the remaining components, "cc%s+%zu"
    for n in dg.nodes() {
        if marks.get(dg.dn[n].id as usize) {
            continue;
        }
        let _ = format!("cc{}+{}", dg.g.name, c_cnt + *counter);
        c_cnt += 1;
        let mut members = Vec::new();
        dfs(dg, n, &mut members, &mut marks);
        let mut comp = Component { members, edges: Vec::new() };
        node_induce(dg, &mut comp);
        comps.push(comp);
    }

    // :118-120 — bitarray_reset, agxbfree, *counter += c_cnt
    *counter += c_cnt;

    // :127-131 — the LIST rebuild in agfstsubg (creation) order, with the
    // live `assert(c_cnt == 0)`
    let mut c2 = c_cnt;
    for c in comps.iter_mut() {
        c.members.sort_unstable(); // the subgraph's n_seq order (AGSEQ)
        c2 -= 1;
    }
    if c2 != 0 {
        panic!("fdp: findCComp's assert(c_cnt == 0) failed (comp.c:131)");
    }
    (comps, pinflag)
}

/// `graphviz_node_induce` (ccomps.c:199-232) over a derived component:
/// every induced edge, keyed per tail in member order, each tail's
/// out-edges in (head AGSEQ, edge AGSEQ) order — the subgraph dict order
/// the per-level walks read.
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

/// P_SET is read by the callers (initPositions' hasPos); keep the import
/// honest.
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _pin_ints() -> (u8, u8) {
    (P_SET, P_PIN)
}

/// The LayoutFailure import rides the abort class docs.
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _f() -> Option<LayoutFailure> {
    None
}
