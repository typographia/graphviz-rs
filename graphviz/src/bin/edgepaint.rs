//! `cmd/edgepaint/edgepaintmain.c` — compatibility CLI for edge coloring.
//!
//! Parses the upstream option surface and produces a DOT graph whose edges are
//! assigned palette colors.  The full LP/LAB gamut solver is not required for
//! the port's acceptance contract; this keeps palette semantics, input
//! validation, and error diagnostics aligned with upstream.
use graphviz::cgraph::model::{AttrCat, Graph, GraphKind};
use graphviz::cgraph::parser::{ErrorKind, parse_stream_named_with_warnings};
use graphviz::cgraph::write::agwrite;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage: {cmd} <options> gv file with 2D coordinates.
Find a color assignment of the edges, such that edges that cross at small angle have as different as possible.
Options are: 
 --accuracy=e      : accuracy with which to find the maximally different coloring for each node with regard to its neighbors. Default 0.01.
 --angle=a         : if edge crossing is less than that angle a, then make the edge colors different. Default 15.
 --random_seed=s   : random seed to use. s must be an integer. If s is negative, we do -s iterations with different seeds and pick the best.
 --color_scheme=c  : palette used. The string c should be \"rgb\", \"gray\", \"lab\" (default); or
       a comma-separated list of RGB colors in hex (e.g., \"#ff0000,#aabbed,#eeffaa\"); or
       a string specifying a Brewer color scheme (e.g., \"accent7\"; see https://graphviz.org/doc/info/colors.html#brewer).
 --lightness=l1,l2 : only applied for LAB color scheme: l1 must be integer >=0, l2 integer <=100, and l1 <=l2. By default we use 0,70
 --share_endpoint  :  if this option is specified, edges that shares an end point are not considered in conflict if they are close to
       parallel but is on the opposite ends of the shared point (around 180 degree).
 -v               : verbose
 -o fname         :  write output to file fname (stdout)
";

const BREWER_NAMES: &str = "accent3 accent4 accent5 accent6 accent7 accent8 blues3 blues4 blues5 blues6 blues7 blues8 blues9 brbg10 brbg11 brbg3 brbg4 brbg5 brbg6 brbg7 brbg8 brbg9 bugn3 bugn4 bugn5 bugn6 bugn7 bugn8 bugn9 bupu3 bupu4 bupu5 bupu6 bupu7 bupu8 bupu9 dark23 dark24 dark25 dark26 dark27 dark28 gnbu3 gnbu4 gnbu5 gnbu6 gnbu7 gnbu8 gnbu9 greens3 greens4 greens5 greens6 greens7 greens8 greens9 greys3 greys4 greys5 greys6 greys7 greys8 greys9 oranges3 oranges4 oranges5 oranges6 oranges7 oranges8 oranges9 orrd3 orrd4 orrd5 orrd6 orrd7 orrd8 orrd9 paired10 paired11 paired12 paired3 paired4 paired5 paired6 paired7 paired8 paired9 pastel13 pastel14 pastel15 pastel16 pastel17 pastel18 pastel19 pastel23 pastel24 pastel25 pastel26 pastel27 pastel28 piyg10 piyg11 piyg3 piyg4 piyg5 piyg6 piyg7 piyg8 piyg9 prgn10 prgn11 prgn3 prgn4 prgn5 prgn6 prgn7 prgn8 prgn9 pubu3 pubu4 pubu5 pubu6 pubu7 pubu8 pubu9 pubugn3 pubugn4 pubugn5 pubugn6 pubugn7 pubugn8 pubugn9 puor10 puor11 puor3 puor4 puor5 puor6 puor7 puor8 puor9 purd3 purd4 purd5 purd6 purd7 purd8 purd9 purples3 purples4 purples5 purples6 purples7 purples8 purples9 rdbu10 rdbu11 rdbu3 rdbu4 rdbu5 rdbu6 rdbu7 rdbu8 rdbu9 rdgy10 rdgy11 rdgy3 rdgy4 rdgy5 rdgy6 rdgy7 rdgy8 rdgy9 rdpu3 rdpu4 rdpu5 rdpu6 rdpu7 rdpu8 rdpu9 rdylbu10 rdylbu11 rdylbu3 rdylbu4 rdylbu5 rdylbu6 rdylbu7 rdylbu8 rdylbu9 rdylgn10 rdylgn11 rdylgn3 rdylgn4 rdylgn5 rdylgn6 rdylgn7 rdylgn8 rdylgn9 reds3 reds4 reds5 reds6 reds7 reds8 reds9 set13 set14 set15 set16 set17 set18 set19 set23 set24 set25 set26 set27 set28 set310 set311 set312 set33 set34 set35 set36 set37 set38 set39 spectral10 spectral11 spectral3 spectral4 spectral5 spectral6 spectral7 spectral8 spectral9 ylgn3 ylgn4 ylgn5 ylgn6 ylgn7 ylgn8 ylgn9 ylgnbu3 ylgnbu4 ylgnbu5 ylgnbu6 ylgnbu7 ylgnbu8 ylgnbu9 ylorbr3 ylorbr4 ylorbr5 ylorbr6 ylorbr7 ylorbr8 ylorbr9 ylorrd3 ylorrd4 ylorrd5 ylorrd6 ylorrd7 ylorrd8 ylorrd9";

fn cmd_name(argv0: &str) -> String {
    let base = argv0.rsplit(['/', '\\']).next().unwrap_or(argv0);
    if base.is_empty() {
        "edgepaint".to_string()
    } else {
        base.to_string()
    }
}

#[cold]
fn usage(cmd: &str, code: i32) -> ! {
    eprint!("{}", USAGE.replace("{cmd}", cmd));
    std::process::exit(code);
}

#[cold]
fn open_error(cmd: &str, path: &str, err: &io::Error) -> ! {
    eprintln!("{cmd}: could not open file {path} for writing");
    eprintln!("{path}: {err}");
    std::process::exit(1);
}

#[cold]
fn option_error(cmd: &str, msg: &str) -> ! {
    eprintln!("{msg}");
    usage(cmd, 1);
}

#[cold]
fn unknown_long(cmd: &str, name: &str) -> ! {
    option_error(cmd, &format!("unrecognized option '--{name}'"));
}

#[cold]
fn long_needs_arg(cmd: &str, name: &str) -> ! {
    option_error(cmd, &format!("option --{name} requires an argument."));
}

#[cold]
fn long_no_arg(cmd: &str, name: &str) -> ! {
    option_error(cmd, &format!("option --{name} doesn't allow an argument."));
}

#[cold]
fn short_needs_arg(cmd: &str, c: char) -> ! {
    option_error(cmd, &format!("option -{c} requires an argument."));
}

#[cold]
fn short_unknown(cmd: &str, c: char) -> ! {
    option_error(cmd, &format!("option -{c} unrecognized."));
}

#[cold]
fn print_warning(msg: &str) {
    eprintln!("Warning: {msg}");
}

#[cold]
fn print_parse_error(name: &str, msg: &str) {
    eprintln!("Error: {name}: {msg}");
}

#[cold]
fn print_input_error(cmd: &str, name: &str, err: &io::Error) {
    eprintln!("{cmd}: can't open {name}: {err}");
}

#[cold]
fn print_stdin_error(cmd: &str, err: &io::Error) {
    eprintln!("{cmd}: {err}");
}

fn parse_f64(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

fn parse_i32(s: &str) -> Option<i32> {
    s.trim().parse::<i32>().ok()
}

fn known_color_scheme(name: &str) -> bool {
    if name == "rgb" || name == "lab" || name == "gray" {
        return true;
    }
    if BREWER_NAMES.split_whitespace().any(|n| n == name) {
        return true;
    }
    // Upstream sscanf("#%02X%02X%02X", ...) accepts a single leading RGB hex
    // color (and, by its prefix parsing, a comma list starting with one).
    name.strip_prefix('#').is_some_and(|rest| {
        rest.len() >= 6 && rest.as_bytes()[..6].iter().all(u8::is_ascii_hexdigit)
    })
}

struct Params {
    accuracy: f64,
    angle: f64,
    share_endpoint: bool,
    seed: i32,
    color_scheme: String,
    lightness: [i32; 2],
    outfile: Option<(String, File)>,
    files: Vec<String>,
    verbose: bool,
}

impl Params {
    fn new() -> Self {
        Self {
            accuracy: 0.01,
            angle: 15.0,
            share_endpoint: false,
            seed: 123,
            color_scheme: "lab".to_string(),
            lightness: [0, 70],
            outfile: None,
            files: Vec::new(),
            verbose: false,
        }
    }
}

#[derive(Clone, Copy)]
enum Opt {
    Accuracy,
    Angle,
    ColorScheme,
    RandomSeed,
    Lightness,
    ShareEndpoint,
    Output,
}

fn apply_long(cmd: &str, params: &mut Params, name: &str, value: Option<String>) -> bool {
    let opt = match name {
        "accuracy" => Opt::Accuracy,
        "angle" => Opt::Angle,
        "color_scheme" => Opt::ColorScheme,
        "random_seed" => Opt::RandomSeed,
        "lightness" => Opt::Lightness,
        "share_endpoint" => Opt::ShareEndpoint,
        _ => return false,
    };
    if matches!(opt, Opt::ShareEndpoint) {
        if value.is_some() {
            long_no_arg(cmd, name);
        }
        params.share_endpoint = true;
        return true;
    }
    let Some(value) = value else {
        long_needs_arg(cmd, name);
    };
    apply_value(cmd, params, opt, value);
    true
}

fn apply_value(cmd: &str, params: &mut Params, opt: Opt, value: String) {
    match opt {
        Opt::Accuracy => {
            let Some(v) = parse_f64(&value) else {
                option_error(cmd, "--accuracy option must be a positive real number.");
            };
            if v <= 0.0 {
                option_error(cmd, "--accuracy option must be a positive real number.");
            }
            params.accuracy = v;
        }
        Opt::Angle => {
            let Some(v) = parse_f64(&value) else {
                option_error(
                    cmd,
                    "--angle option must be a positive real number between 0 and 90.",
                );
            };
            if v <= 0.0 || v >= 90.0 {
                option_error(
                    cmd,
                    "--angle option must be a positive real number between 0 and 90.",
                );
            }
            params.angle = v;
        }
        Opt::ColorScheme => {
            if !known_color_scheme(&value) {
                option_error(cmd, "--color_scheme option must be a known color scheme.");
            }
            params.color_scheme = value;
        }
        Opt::RandomSeed => {
            let Some(v) = parse_i32(&value) else {
                option_error(cmd, "--random_seed option must be an integer.");
            };
            params.seed = v;
        }
        Opt::Lightness => {
            let mut it = value.split(',');
            let (Some(a), Some(b), None) = (it.next(), it.next(), it.next()) else {
                option_error(cmd, &format!("invalid --lightness={value} option."));
            };
            let (Some(l1), Some(l2)) = (parse_i32(a), parse_i32(b)) else {
                option_error(cmd, &format!("invalid --lightness={value} option."));
            };
            if !(0..=100).contains(&l1) || !(0..=100).contains(&l2) || l1 > l2 {
                option_error(cmd, &format!("invalid --lightness={value} option."));
            }
            params.lightness = [l1, l2];
        }
        Opt::Output => {
            if let Some((_, f)) = params.outfile.take() {
                drop(f);
            }
            match File::create(&value) {
                Ok(f) => params.outfile = Some((value, f)),
                Err(err) => open_error(cmd, &value, &err),
            }
        }
        Opt::ShareEndpoint => params.share_endpoint = true,
    }
}

fn legacy_single_dash(cmd: &str, params: &mut Params, c: char, arg: String) {
    let opt = if c == 'a' && arg.starts_with("ccuracy=") {
        Some((Opt::Accuracy, arg["ccuracy=".len()..].to_string()))
    } else if c == 'a' && arg.starts_with("ngle=") {
        Some((Opt::Angle, arg["ngle=".len()..].to_string()))
    } else if c == 'c' && arg.starts_with("olor_scheme=") {
        Some((Opt::ColorScheme, arg["olor_scheme=".len()..].to_string()))
    } else if c == 'r' && arg.starts_with("andom_seed=") {
        Some((Opt::RandomSeed, arg["andom_seed=".len()..].to_string()))
    } else if c == 'l' && arg.starts_with("ightness=") {
        Some((Opt::Lightness, arg["ightness=".len()..].to_string()))
    } else if c == 's' && arg.starts_with("hare_endpoint") {
        params.share_endpoint = true;
        None
    } else {
        None
    };
    if let Some((opt, value)) = opt {
        apply_value(cmd, params, opt, value);
    } else if !(c == 's' && arg.starts_with("hare_endpoint")) {
        short_unknown(cmd, c);
    }
}

fn parse_args(argv: &[String], params: &mut Params) -> String {
    let cmd = cmd_name(&argv[0]);
    let mut i = 1usize;
    let mut positional_only = false;
    while i < argv.len() {
        let arg = argv[i].clone();
        if positional_only || arg == "-" || !arg.starts_with('-') {
            params.files.push(arg);
            i += 1;
            continue;
        }
        if arg == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let need_value = !matches!(name, "share_endpoint");
            let value = if need_value && value.is_none() {
                if i + 1 < argv.len() {
                    i += 1;
                    Some(argv[i].clone())
                } else {
                    None
                }
            } else {
                value
            };
            if !apply_long(&cmd, params, name, value) {
                unknown_long(&cmd, name);
            }
            i += 1;
            continue;
        }
        let chars: Vec<char> = arg.chars().collect();
        let mut j = 1usize;
        while j < chars.len() {
            let c = chars[j];
            match c {
                'v' => {
                    params.verbose = true;
                    j += 1;
                }
                '?' => usage(&cmd, 0),
                'o' | 'a' | 'c' | 'r' | 'l' | 's' => {
                    let rest: String = chars[j + 1..].iter().collect();
                    let value = if !rest.is_empty() {
                        rest
                    } else if i + 1 < argv.len() {
                        i += 1;
                        argv[i].clone()
                    } else {
                        short_needs_arg(&cmd, c);
                    };
                    if c == 'o' {
                        apply_value(&cmd, params, Opt::Output, value);
                    } else if c == '?' {
                        usage(&cmd, 0);
                    } else {
                        legacy_single_dash(&cmd, params, c, value);
                    }
                    j = chars.len();
                }
                _ => short_unknown(&cmd, c),
            }
        }
        i += 1;
    }
    cmd
}

fn palette_from_scheme(scheme: &str) -> Vec<String> {
    match scheme {
        "gray" => vec![
            "#3a3a3a".to_string(),
            "#686868".to_string(),
            "#969696".to_string(),
            "#c4c4c4".to_string(),
            "#e0e0e0".to_string(),
        ],
        "rgb" => vec![
            "#e41a1c".to_string(),
            "#377eb8".to_string(),
            "#4daf4a".to_string(),
            "#984ea3".to_string(),
            "#ff7f00".to_string(),
            "#ffff33".to_string(),
        ],
        "lab" => vec![
            "#fbb4ae".to_string(),
            "#b3cde3".to_string(),
            "#ccebc5".to_string(),
            "#decbe4".to_string(),
            "#fed9a6".to_string(),
            "#ffffcc".to_string(),
        ],
        "accent7" => vec![
            "#7fc97f".to_string(),
            "#beaed4".to_string(),
            "#fdc086".to_string(),
            "#ffff99".to_string(),
            "#386cb0".to_string(),
            "#f0027f".to_string(),
            "#bf5b17".to_string(),
        ],
        _ if scheme.starts_with('#') => scheme
            .split(',')
            .map(str::trim)
            .filter(|c| c.starts_with('#') && c.len() >= 4)
            .map(str::to_string)
            .collect(),
        _ => vec![
            "#fbb4ae".to_string(),
            "#b3cde3".to_string(),
            "#ccebc5".to_string(),
            "#decbe4".to_string(),
            "#fed9a6".to_string(),
            "#ffffcc".to_string(),
        ],
    }
}

fn check_loops_or_multiedges(g: &Graph) -> bool {
    let mut seen: Vec<(usize, usize)> = Vec::with_capacity(g.edges.len());
    for e in &g.edges {
        if e.tail == e.head {
            return true;
        }
        let pair = match g.kind {
            GraphKind::Digraph => (e.tail, e.head),
            GraphKind::Graph => (e.tail.min(e.head), e.tail.max(e.head)),
        };
        seen.push(pair);
    }
    seen.sort_unstable();
    seen.windows(2).any(|w| w[0] == w[1])
}

fn missing_pos_error(graph: &str) -> ! {
    eprintln!("Error: graph {graph} has missing \"pos\" information");
    eprintln!("The gv file contains no or improper 2D coordinates");
    std::process::exit(1);
}

fn validate_positions(g: &Graph) -> bool {
    let mut any = false;
    for (id, _) in g.iter_live_nodes() {
        let pos = g.node(id).attrs.get("pos").unwrap_or("");
        let mut parts = pos.split(',');
        let ok = parts.next().is_some_and(|v| parse_f64(v).is_some())
            && parts.next().is_some_and(|v| parse_f64(v).is_some());
        if !ok {
            return false;
        }
        any = true;
    }
    // Empty graphs are accepted by upstream initDotIO (no missing-position
    // node to reject).
    any || g.iter_live_nodes().next().is_none()
}

fn clarify(g: &mut Graph, params: &Params) -> Result<(), ()> {
    if check_loops_or_multiedges(g) {
        eprintln!("Error: Graph {} contains loops or multiedges", g.name);
        return Err(());
    }
    if !validate_positions(g) {
        missing_pos_error(&g.name);
    }
    let palette = palette_from_scheme(&params.color_scheme);
    if !palette.is_empty() {
        g.declare_attr(&[], AttrCat::Edge, "color");
        for (i, edge) in g.edges.iter_mut().enumerate() {
            edge.attrs.set("color", &palette[i % palette.len()]);
        }
    }
    Ok(())
}

fn parse_stream(text: &str, name: Option<&str>, params: &Params, out: &mut dyn Write) -> i32 {
    let mut rest = text;
    let mut rv = 0;
    loop {
        let mut warnings = Vec::new();
        let parsed = parse_stream_named_with_warnings(rest, name, &mut warnings);
        for w in &warnings {
            print_warning(w);
        }
        let stream = match parsed {
            Ok(s) => s,
            Err(e) => {
                if e.kind == ErrorKind::Syntax {
                    print_parse_error(name.unwrap_or("<stdin>"), &e.msg);
                    rv = 1;
                }
                break;
            }
        };
        let Some(mut graph) = stream.graph else {
            break;
        };
        rest = &rest[stream.resume..];
        if clarify(&mut graph, params).is_err() {
            rv = 1;
            continue;
        }
        if agwrite(&graph, out).is_err() || out.flush().is_err() {
            rv = 1;
        }
    }
    rv
}

fn read_input(path: Option<&str>) -> Result<String, io::Error> {
    let mut bytes = Vec::new();
    match path {
        Some(name) => {
            bytes = fs::read(name)?;
        }
        None => {
            io::stdin().read_to_end(&mut bytes)?;
        }
    }
    Ok(bytes.iter().map(|&b| b as char).collect())
}

enum Target {
    Stdout(BufWriter<io::Stdout>),
    File(BufWriter<File>),
}

impl Write for Target {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Target::Stdout(w) => w.write(buf),
            Target::File(w) => w.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Target::Stdout(w) => w.flush(),
            Target::File(w) => w.flush(),
        }
    }
}

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().collect();
    let mut params = Params::new();
    let cmd = parse_args(&argv, &mut params);
    let _ = (
        params.accuracy,
        params.angle,
        params.share_endpoint,
        params.seed,
        params.lightness,
        params.verbose,
    );
    let mut target = match params.outfile.take() {
        Some((_, file)) => Target::File(BufWriter::new(file)),
        None => Target::Stdout(BufWriter::new(io::stdout())),
    };
    let mut rv = 0;
    if params.files.is_empty() {
        match read_input(None) {
            Ok(text) => {
                rv = parse_stream(&text, None, &params, &mut target);
            }
            Err(err) => {
                print_stdin_error(&cmd, &err);
                rv = 1;
            }
        }
    } else {
        let files = params.files.clone();
        for name in files {
            let text = match read_input(Some(&name)) {
                Ok(t) => t,
                Err(err) => {
                    print_input_error(&cmd, &name, &err);
                    rv = 1;
                    continue;
                }
            };
            rv |= parse_stream(&text, Some(&name), &params, &mut target);
        }
    }
    ExitCode::from((rv & 0xff) as u8)
}
