# Tcl binding status and rtcl reuse plan

Graphviz upstream ships Tcl language bindings (`gv::*` in `tclpkg/gv/test.tcl`,
plus `tcldot`/`Tclpathplan` helpers).  `graphviz-rs` does **not** support Tcl
today, so `acceptance/upstream/gv_acceptance_plugin.py` blocks `tclsh` in
`shutil.which()` and those upstream tests are explicit skips (no silent gaps).

## Planned reuse of `coreseekdev/rtcl`

We already own the Rust Tcl interpreter `rtcl` (`~/src.note/rtcl` locally).
Rather than build a C Tcl extension (which would require a C ABI and Tcl
headers), the planned integration is:

1. **Embed `rtcl_core::Interp`** in a small host binary or test shim.
2. Register native Tcl commands matching the `tclpkg/gv` surface:
   `gv::graph`, `gv::digraph`, `gv::strictgraph`, `gv::strictdigraph`,
   `gv::read`, `gv::readstring`, `gv::node`, `gv::edge`, `gv::setv`, `gv::getv`,
   `gv::rm`, `gv::nameof`, iterators (`firstnode`/`nextnode`, `firstout`/`nextout`,
   `firstattr`/`nextattr`, `ok`), and `gv::layout`/`gv::render`.
   These commands can share the graph model/CLI bridge from
   `acceptance/python/gv.py` (or call the Rust library directly).
3. Provide a `tclsh`-compatible shim backed by `rtcl` for upstream tests; graph
   loading (`package require ...`) maps to registering those native commands
   instead of loading `libgv_tcl.so`.
4. Tcl `Tclpathplan`/`tcldot` commands are separate scope; add them only when
   their algorithms are covered by the Rust library.

The upstream `tclsh` tests are tracked in the plugin's blocked-tool list today
and will move to a dedicated `acceptance/tcl/` pytest target when rtcl is wired
in; until then they remain explicit skips, never false passes.
