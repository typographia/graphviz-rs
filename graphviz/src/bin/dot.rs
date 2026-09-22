//! `dot` binary entry point (upstream `$GV_C/cmd/dot/dot.c`).

fn main() {
    std::process::exit(graphviz::run(std::env::args().collect()));
}
