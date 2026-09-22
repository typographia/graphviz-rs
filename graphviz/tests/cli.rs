#[test]
fn version_flag_matches_c() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-V").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr),
               "dot - graphviz version 16.1.0\n");
}

#[test]
fn version_flag_exits_zero() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-V").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}

/// Flag reference appended after the `Usage:` line, byte-matched to upstream
/// `dotneato_usage` emission order (`$GV_C/lib/common/input.c:90-96`):
/// neatoFlags, fdpFlags, configFlags, genericItems, neatoItems, fdpItems,
/// configItems — including C's trailing spaces.
const USAGE_BODY: &str = concat!(
    "(additional options for neato)    [-x] [-n<v>]\n",
    "(additional options for fdp)      [-L(gO)] [-L(nUCT)<val>]\n",
    "(additional options for config)  [-cv]\n",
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
    "\n",
    " -n[v]       - No layout mode 'v' (=1)\n",
    " -x          - Reduce graph\n",
    "\n",
    " -Lg         - Don't use grid\n",
    " -LO         - Use old attractive force\n",
    " -Lm<l>      - Set m-limit to l\n",
    " -Ln<i>      - Set number of iterations to i\n",
    " -LU<i>      - Set unscaled factor to i\n",
    " -LC<v>      - Set overlap expansion factor to v\n",
    " -LT[*]<v>   - Set temperature (temperature factor) to v\n",
    "\n",
    " -c          - Configure plugins (Writes $prefix/lib/graphviz/config \n",
    "               with available plugin information.  Needs write privilege.)\n",
    " -?          - Print usage and exit\n",
);

#[test]
fn no_arguments_prints_usage_to_stderr_and_exits_one() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Upstream interpolates `argv[0]` verbatim into the `Usage:` line.
    let expected = format!(
        "Usage: {} [-Vv?] [-(GNEA)name=val] [-(KTlso)<val>] <dot files>\n{USAGE_BODY}",
        env!("CARGO_BIN_EXE_dot"),
    );
    assert_eq!(stderr, expected);
    assert_eq!(out.status.code(), Some(1));
}
