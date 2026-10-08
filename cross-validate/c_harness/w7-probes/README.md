# w7-probes — the fdp allocator-model reproduction assets

The bounded glibc allocator model (`graphviz/src/layout/fdp/cshadow.rs`)
was derived and validated with these tools against the reference build.
`/tmp` loses them; these are the committed copies.

## mtrace_malloc_backtrace.c / .so

The LD_PRELOAD malloc/calloc/free logger: records every 0x70-class
(89..112-byte request) event with a backtrace — the chunk stream the
derived-node address order reads.  Rebuild:

    gcc -shared -fPIC -rdynamic -o mtrace_malloc_backtrace.so \
        mtrace_malloc_backtrace.c -ldl

Run (ASLR off so the addresses match a gdb run):

    setarch $(uname -m) -R env MTRACE_OUT=/tmp/out.txt \
        LD_PRELOAD=$PWD/mtrace_malloc_backtrace.so \
        ref-root/bin/dot -Kfdp -Tcanon graph.gv

Symbolize the `dot(+0x...)` offsets with `nm bin/dot_static` + a
bisect over the sorted text symbols.

## dnaddr7.py

The gdb derived-node address probe: breaks on `mkDeriveNode`, finishes
each call, prints `DN|<name>|<chunk address>` — the reference's
derived-node address order (the model's truth table).  Run:

    setarch $(uname -m) -R env GVF=graph.gv gdb -batch -x dnaddr7.py \
        --args ref-root/bin/dot -Kfdp -Tplain graph.gv

(The `finish`-based sibling dgorder.py walks `agnameof` per call.)

## The validated truth table (address order vs cshadow)

Heawood [1,0,2,3,...], Petersen, NaN, star, ER-like, h086, jsort's full
61-node order — every entry matches (see the W7 ledger, RULEBOOK #48c).

## shadow_sim.py + msfix_allclass.py + msfixmain.py (ruling 3, 2026-10-08)

The consolidation-calibration assets.  `msfix.py` = the fixed-site
all-class tracer (malloc/calloc/free entry logs + the fixed
mkDeriveNode return site for the derived Agnode_t chunks) — complete
streams, no accumulation; gate the breakpoints after `main` (the
loader's early malloc otherwise pollutes).  `shadow_sim.py` = the
per-class glibc state machine (tcache cap 7, per-class fastbins,
consolidate at >0x80 requests, unsorted/smallbin paths) over such a
trace + the DN-truth comparison — the calibration harness for the
arena-bins layer.

Measured boundary (ledger 48d final slice): on oldarrows (5856
all-class events, 293 consolidations) the derives carve fresh-
ascending while the traced fastbin holds ten unpopped holes — the
unsorted/smallbin serve order is the missing semantics.  msfix_*.txt
in /tmp hold the complete marked traces of crazy/clust2/oldarrows/
ldbxtried/sdh (regenerable).

CAUTION: per-call temporary return-address breakpoints (the earlier
mstream4.py approach) lose ~85% of events on big graphs — the fixed
site + entry-log combination above is the working recipe.  And
LD_PRELOAD interposers shift the heap map: never mix their addresses
with the gdb-run truth tables.
