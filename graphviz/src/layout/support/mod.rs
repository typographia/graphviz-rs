//! Engine-adjacent support libraries — `lib/` packages the engines reach but
//! which are not dotgen proper.  Design §4's module map rows: `pack/` →
//! [`pack`] (lib/pack: graph/rectangle packing, the doDot pack branch's
//! backend and compound.c's closure neighbour), `pathplan/` → [`pathplan`]
//! (lib/pathplan: the polygon router Pshortestpath/Proutespline stack,
//! T6b), `routespl.c` → [`routespl`] (lib/common/routespl.c: the box-path
//! router `routesplines`/`routepolylines` over the pathplan pair, T6b) and
//! `ccomps.c` → [`ccomps`] (lib/pack/ccomps.c: the connected-component
//! decomposition + `graphviz_node_induce`, W1 — the M2 engines'
//! per-component entry, pack.rs's module-docs gap closed).

pub mod ccomps;
pub(crate) mod cycles;
pub mod nodeinit;
pub(crate) mod ortho;
pub mod pack;
pub mod pathplan;
pub mod routespl;
