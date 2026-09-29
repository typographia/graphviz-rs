//! Engine-adjacent support libraries — `lib/` packages the engines reach but
//! which are not dotgen proper.  Design §4's module map row: `pack/` →
//! [`pack`] (lib/pack: graph/rectangle packing, the doDot pack branch's
//! backend and compound.c's closure neighbour).

pub mod pack;
