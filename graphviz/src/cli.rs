//! `dot` command line interface.
//!
//! This task implements only `-V` and the no-arguments usage message, mirroring
//! upstream `$GV_C/lib/common/input.c` (`dotneato_usage`, the `-V` branch of
//! `dotneato_args_initialize`). Full flag parsing is ported in a later M0 task.

use crate::VERSION;

/// Program name used in messages. Upstream derives it from `argv[0]`'s basename
/// (`dotneato_basename`); the binary installed by this crate is always `dot`.
const CMD_NAME: &str = "dot";

/// Exit code when usage is printed due to missing input (upstream exits 1 with
/// `GvExitOnUsage` set, as `cmd/dot` does).
const EXIT_USAGE: i32 = 1;

/// Version banner printed by `-V`, byte-matching the M0 plan (upstream appends
/// the build date in parentheses; the port fixes the date-free form).
fn version_banner() -> String {
    format!("{CMD_NAME} - graphviz version {VERSION}")
}

/// Full usage message; upstream interpolates `argv[0]` verbatim into the
/// `Usage:` line, then appends the flag reference below. Emission order and
/// bytes mirror upstream `dotneato_usage` (`$GV_C/lib/common/input.c`):
/// `usageFmt`, then the three `(additional options for …)` flag headers, then
/// `genericItems`, `neatoItems`, `fdpItems`, `configItems` — trailing spaces
/// included.
fn usage_message(argv0: Option<&str>) -> String {
    let argv0 = argv0.unwrap_or(CMD_NAME);
    let usage_line = format!("Usage: {argv0} [-Vv?] [-(GNEA)name=val] [-(KTlso)<val>] <dot files>\n");
    let body = concat!(
        // neatoFlags
        "(additional options for neato)    [-x] [-n<v>]\n",
        // fdpFlags
        "(additional options for fdp)      [-L(gO)] [-L(nUCT)<val>]\n",
        // configFlags
        "(additional options for config)  [-cv]\n",
        // genericItems
        "\n",
        " -V          - Print version and exit\n",
        " -v[n]       - Enable verbose mode at level 1, or set to the level 'n' if provided\n",
        " -Gname=val  - Set graph attribute 'name' to 'val'\n",
        " -Nname=val  - Set node attribute 'name' to 'val'\n",
        " -Ename=val  - Set edge attribute 'name' to 'val'\n",
        " -Aname=val  - Set attribute 'name' to 'val' for graph, node, and edge\n",
        " -Tv         - Set output format to 'v'\n",
        " -Kv         - Set layout engine to 'v' (overrides default based on command name)\n",
        " -lv         - Use external library 'v'\n",
        " -ofile      - Write output to 'file'\n",
        " -O          - Automatically generate an output filename based on the input filename with a .'format' appended. (Causes all -ofile options to be ignored.) \n",
        " -P          - Internally generate a graph of the current plugins. \n",
        " -q[l]       - Set level of message suppression (=1)\n",
        " -s[v]       - Scale input by 'v' (=72)\n",
        " -y          - Invert y coordinate in output\n",
        // neatoItems
        "\n",
        " -n[v]       - No layout mode 'v' (=1)\n",
        " -x          - Reduce graph\n",
        // fdpItems
        "\n",
        " -Lg         - Don't use grid\n",
        " -LO         - Use old attractive force\n",
        " -Lm<l>      - Set m-limit to l\n",
        " -Ln<i>      - Set number of iterations to i\n",
        " -LU<i>      - Set unscaled factor to i\n",
        " -LC<v>      - Set overlap expansion factor to v\n",
        " -LT[*]<v>   - Set temperature (temperature factor) to v\n",
        // configItems
        "\n",
        " -c          - Configure plugins (Writes $prefix/lib/graphviz/config \n",
        "               with available plugin information.  Needs write privilege.)\n",
        " -?          - Print usage and exit\n",
    );
    format!("{usage_line}{body}")
}

/// Runs the `dot` CLI over `argv` (including `argv[0]`) and returns the exit code.
pub fn run(argv: Vec<String>) -> i32 {
    let args: &[String] = if argv.is_empty() { &[] } else { &argv[1..] };

    if args.iter().any(|arg| arg == "-V") {
        eprintln!("{}", version_banner());
        return 0;
    }

    // No arguments and no stdin file: print usage to stderr and fail, as the
    // plan specifies for this task.
    if args.is_empty() {
        let argv0 = argv.first().map(String::as_str);
        eprint!("{}", usage_message(argv0));
        return EXIT_USAGE;
    }

    // Remaining flags and input files are handled by later M0 tasks.
    0
}
