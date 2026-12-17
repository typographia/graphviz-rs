// Entry TableGen file for the unified Drawing IR.  Regenerate with:
//   cargo run -p drawing-ir-tblgen -- --td crates/drawing-ir/defs/ir.td \
//       --out crates/drawing-ir/src/schema_gen.rs
include "base.td"
include "dialects.td"
include "types.td"
include "attrs.td"
include "algorithms.td"
include "plan.td"
include "diagram.td"
include "layout.td"
include "draw.td"
include "pptx.td"
include "sysml.td"
include "opm.td"
include "penrose.td"
include "paperdraw.td"
include "pipeline.td"
include "layer.td"
