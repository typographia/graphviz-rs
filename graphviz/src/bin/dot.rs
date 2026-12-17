//! `dot` binary entry point (upstream `$GV_C/cmd/dot/dot.c`).
#[cfg(feature = "alloc-stats")]
#[global_allocator]
static GLOBAL: alloc_probe::CountingAlloc = alloc_probe::CountingAlloc;
fn main() {
    let args: Vec<String> = std::env::args().collect_vec();
    let code = graphviz::run(&args);
    #[cfg(feature = "alloc-stats")]
    alloc_probe::print_stats_if_env("DOT_ALLOC_STATS");
    std::process::exit(code);
}
use graphviz::common::iter::IteratorExt as _;
