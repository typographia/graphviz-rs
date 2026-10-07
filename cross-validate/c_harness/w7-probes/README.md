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
