//! `dot` binary entry point (upstream `$GV_C/cmd/dot/dot.c`).

// Opt-in allocation accounting (profiling only, never a default feature):
// `cargo build --features alloc-stats` installs the counting allocator from
// the shared rust-perf-lint toolbox, and `DOT_ALLOC_STATS=1` prints the
// one-line exit ledger (allocs/bytes/live/peak/size buckets).  See
// docs/PERF-TOOLBOX.md; default builds are byte-identical without it.
#[cfg(feature = "alloc-stats")]
#[global_allocator]
static GLOBAL: alloc_probe::CountingAlloc = alloc_probe::CountingAlloc;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = graphviz::run(&args);
    #[cfg(feature = "alloc-stats")]
    alloc_probe::print_stats_if_env("DOT_ALLOC_STATS");
    std::process::exit(code);
}
