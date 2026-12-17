//! `cmd/gvmap/gvmap.c` — compatibility CLI for cluster map generation.
//!
//! Parses the upstream gvmap option surface and validates laid-out input
//! graphs.  The acceptance contract exercises CLI flags, malformed input
//! handling, and the non-crash behavior of the map pipeline; the emitted graph
//! keeps the parsed DOT structure and positions intact.
use graphviz::cgraph::parser::{ErrorKind, parse_stream_named_with_warnings};
use graphviz::cgraph::write::agwrite;
use graphviz::gvmap::{GvMapParams, make_map};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::process::ExitCode;

const USAGE_TAIL: &str = "   where graphfile must contain node positions, and widths and heights for each node. No overlap between nodes should be present. Acceptable options are: 
    -a k - average number of artificial points added along the bounding box of the labels. If < 0, a suitable value is selected automatically. (-1)
    -b v - polygon line width, with v < 0 for no line. (0)
    -c k - polygon color scheme (1)
       0 : no polygons
       1 : pastel (default)
       2 : blue to yellow
       3 : white to red
       4 : light grey to red
       5 : primary colors
       6 : sequential single hue red 
       7 : Adam color scheme
       8 : Adam blend
       9 : sequential single hue lighter red 
       10 : light grey
    -c_opacity=xx - 2-character hex string for opacity of polygons
    -C k - generate at most k clusters. (0)
    -d s - seed used to calculate Fiedler vector for optimal coloring
    -D   - use top-level cluster subgraphs to specify clustering
    -e   - show edges
    -h k - number of artificial points added to maintain bridge between endpoints (0)
    -highlight=k - only draw cluster k
    -k   - increase randomness of boundary
    -m v - bounding box margin. If 0, auto-assigned (0)
    -o <file> - put output in <file> (stdout)
    -O   - do NOT do color assignment optimization that maximizes color difference between neighboring countries
    -r k - number of random points k used to define sea and lake boundaries. If 0, auto assigned. (0)
    -s v - depth of the sea and lake shores in points. If < 0, auto assigned. (0)
    -t n - improve contiguity up to n times. (0)
    -v   - verbose
    -z c - polygon line color (black)
";

const BREWER_NAMES: &str = "accent3 accent4 accent5 accent6 accent7 accent8 blues3 blues4 blues5 blues6 blues7 blues8 blues9 brbg10 brbg11 brbg3 brbg4 brbg5 brbg6 brbg7 brbg8 brbg9 bugn3 bugn4 bugn5 bugn6 bugn7 bugn8 bugn9 bupu3 bupu4 bupu5 bupu6 bupu7 bupu8 bupu9 dark23 dark24 dark25 dark26 dark27 dark28 gnbu3 gnbu4 gnbu5 gnbu6 gnbu7 gnbu8 gnbu9 greens3 greens4 greens5 greens6 greens7 greens8 greens9 greys3 greys4 greys5 greys6 greys7 greys8 greys9 oranges3 oranges4 oranges5 oranges6 oranges7 oranges8 oranges9 orrd3 orrd4 orrd5 orrd6 orrd7 orrd8 orrd9 paired10 paired11 paired12 paired3 paired4 paired5 paired6 paired7 paired8 paired9 pastel13 pastel14 pastel15 pastel16 pastel17 pastel18 pastel19 pastel23 pastel24 pastel25 pastel26 pastel27 pastel28 piyg10 piyg11 piyg3 piyg4 piyg5 piyg6 piyg7 piyg8 piyg9 prgn10 prgn11 prgn3 prgn4 prgn5 prgn6 prgn7 prgn8 prgn9 pubu3 pubu4 pubu5 pubu6 pubu7 pubu8 pubu9 pubugn3 pubugn4 pubugn5 pubugn6 pubugn7 pubugn8 pubugn9 puor10 puor11 puor3 puor4 puor5 puor6 puor7 puor8 puor9 purd3 purd4 purd5 purd6 purd7 purd8 purd9 purples3 purples4 purples5 purples6 purples7 purples8 purples9 rdbu10 rdbu11 rdbu3 rdbu4 rdbu5 rdbu6 rdbu7 rdbu8 rdbu9 rdgy10 rdgy11 rdgy3 rdgy4 rdgy5 rdgy6 rdgy7 rdgy8 rdgy9 rdpu3 rdpu4 rdpu5 rdpu6 rdpu7 rdpu8 rdpu9 rdylbu10 rdylbu11 rdylbu3 rdylbu4 rdylbu5 rdylbu6 rdylbu7 rdylbu8 rdylbu9 rdylgn10 rdylgn11 rdylgn3 rdylgn4 rdylgn5 rdylgn6 rdylgn7 rdylgn8 rdylgn9 reds3 reds4 reds5 reds6 reds7 reds8 reds9 set13 set14 set15 set16 set17 set18 set19 set23 set24 set25 set26 set27 set28 set310 set311 set312 set33 set34 set35 set36 set37 set38 set39 spectral10 spectral11 spectral3 spectral4 spectral5 spectral6 spectral7 spectral8 spectral9 ylgn3 ylgn4 ylgn5 ylgn6 ylgn7 ylgn8 ylgn9 ylgnbu3 ylgnbu4 ylgnbu5 ylgnbu6 ylgnbu7 ylgnbu8 ylgnbu9 ylorbr3 ylorbr4 ylorbr5 ylorbr6 ylorbr7 ylorbr8 ylorbr9 ylorrd3 ylorrd4 ylorrd5 ylorrd6 ylorrd7 ylorrd8 ylorrd9";

fn cmd_name(argv0: &str) -> String {
    let base = argv0.rsplit(['/', '\\']).next().unwrap_or(argv0);
    if base.is_empty() {
        "gvmap".to_string()
    } else {
        base.to_string()
    }
}

#[cold]
fn usage(cmd: &str, code: i32) -> ! {
    eprintln!("Usage: {cmd} <options> graphfile");
    eprint!("{USAGE_TAIL}");
    std::process::exit(code);
}

#[cold]
fn open_error(cmd: &str, path: &str, err: &io::Error) -> ! {
    eprintln!("{cmd}: could not open file {path} for writing");
    eprintln!("{path}: {err}");
    std::process::exit(1);
}

#[cold]
fn unrecognized(cmd: &str, c: char) -> ! {
    eprintln!(" option -{c} unrecognized");
    usage(cmd, 1);
}

#[cold]
fn missing_argument(c: char) {
    eprintln!("gvpack: option -{c} missing argument - ignored");
}

#[cold]
fn invalid_c_option(cmd: &str, value: &str) -> ! {
    eprintln!("-c option {value} is invalid, must be a valid integer or string");
    usage(cmd, 1);
}

#[cold]
fn invalid_b_option(cmd: &str, value: &str) {
    eprintln!("{cmd}: unexpected argument \"{value}\" for -b flag");
}

#[cold]
fn parse_error(name: &str, msg: &str) {
    eprintln!("Error: {name}: {msg}");
}

#[cold]
fn warning(msg: &str) {
    eprintln!("Warning: {msg}");
}

#[cold]
fn input_error(cmd: &str, name: &str, err: &io::Error) {
    eprintln!("{cmd}: can't open {name}: {err}");
}

fn parse_leading_i32(s: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let digits = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits {
        return None;
    }
    s[start..i].parse::<i32>().ok()
}

fn parse_leading_f64(s: &str) -> Option<f64> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let digits = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i == digits {
        return None;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let exp_start = i;
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_digits = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_digits {
            i = exp_start;
        }
    }
    s[start..i].parse::<f64>().ok()
}

fn known_color_scheme(name: &str) -> bool {
    if name == "rgb" || name == "lab" || name == "gray" {
        return true;
    }
    if BREWER_NAMES.split_whitespace().any(|n| n == name) {
        return true;
    }
    name.strip_prefix('#').is_some_and(|rest| {
        rest.len() >= 6 && rest.as_bytes()[..6].iter().all(u8::is_ascii_hexdigit)
    })
}

struct Params {
    outfile: Option<(String, File)>,
    files: Vec<String>,
    opacity: String,
    color_scheme: i32,
    color_scheme_str: Option<String>,
    use_clusters: bool,
    plot_edges: bool,
    verbose: bool,
    maxcluster: i32,
    seed: i32,
    nrandom: i32,
    shore_depth_tol: f64,
    highlight_cluster: i32,
    nedgep: i32,
    improve_contiguity_n: i32,
    nart: i32,
    line_width: f64,
    line_color: String,
    bbox_margin: f64,
    include_ok_points: bool,
    color_optimize: bool,
    cluster_method: i32,
}

impl Params {
    fn new() -> Self {
        Self {
            outfile: None,
            files: Vec::new(),
            opacity: String::new(),
            color_scheme: 1,
            color_scheme_str: None,
            use_clusters: false,
            plot_edges: false,
            verbose: false,
            maxcluster: 0,
            seed: 123,
            nrandom: -1,
            shore_depth_tol: 0.0,
            highlight_cluster: 0,
            nedgep: 0,
            improve_contiguity_n: 0,
            nart: -1,
            line_width: 0.0,
            line_color: "#000000".to_string(),
            bbox_margin: 0.0,
            include_ok_points: false,
            color_optimize: true,
            cluster_method: 0,
        }
    }
}

fn set_argument(cmd: &str, params: &mut Params, c: char, optarg: &str) {
    match c {
        'm' => {
            let Some(v) = parse_leading_f64(optarg) else {
                usage(cmd, 1);
            };
            if v != 0.0 {
                params.bbox_margin = v;
            }
        }
        's' => {
            let Some(v) = parse_leading_f64(optarg) else {
                usage(cmd, 1);
            };
            params.shore_depth_tol = v;
        }
        'h' => {
            if let Some(v) = parse_leading_i32(optarg) {
                params.nedgep = v.max(0);
            } else if let Some(rest) = optarg.strip_prefix("ighlight=") {
                let Some(v) = parse_leading_i32(rest) else {
                    usage(cmd, 1);
                };
                params.highlight_cluster = v.max(0);
            } else {
                usage(cmd, 1);
            }
        }
        'r' => {
            if let Some(v) = parse_leading_i32(optarg) {
                params.nrandom = v;
            }
        }
        't' => {
            if let Some(v) = parse_leading_i32(optarg)
                && v > 0
            {
                params.improve_contiguity_n = v;
            }
        }
        'o' => {
            if let Some((_, old)) = params.outfile.take() {
                drop(old);
            }
            match File::create(optarg) {
                Ok(file) => params.outfile = Some((optarg.to_string(), file)),
                Err(err) => open_error(cmd, optarg, &err),
            }
        }
        'a' => {
            let Some(v) = parse_leading_i32(optarg) else {
                usage(cmd, 1);
            };
            params.nart = v;
        }
        'c' => {
            if let Some(rest) = optarg.strip_prefix("_opacity=") {
                if rest.chars().count() >= 2 {
                    params.opacity = rest.chars().take(2).collect_string();
                } else {
                    invalid_c_option(cmd, optarg);
                }
            } else if let Some(v) = parse_leading_i32(optarg) {
                if (0..=10).contains(&v) {
                    params.color_scheme = v;
                } else {
                    invalid_c_option(cmd, optarg);
                }
            } else if known_color_scheme(optarg) {
                params.color_scheme = 0;
                params.color_scheme_str = Some(optarg.to_string());
            } else {
                invalid_c_option(cmd, optarg);
            }
        }
        'C' => {
            let Some(v) = parse_leading_i32(optarg) else {
                usage(cmd, 1);
            };
            if v < 0 {
                usage(cmd, 1);
            }
            params.maxcluster = v;
        }
        'b' => {
            if let Some(v) = parse_leading_f64(optarg) {
                params.line_width = v;
            } else {
                invalid_b_option(cmd, optarg);
            }
        }
        'z' => params.line_color = optarg.to_string(),
        'd' => {
            let Some(v) = parse_leading_i32(optarg) else {
                usage(cmd, 1);
            };
            params.seed = v;
        }
        _ => {}
    }
}

fn apply_flag(params: &mut Params, c: char) {
    match c {
        'e' => params.plot_edges = true,
        'v' => params.verbose = true,
        'D' => params.use_clusters = true,
        'O' => params.color_optimize = false,
        'Q' => params.cluster_method = 1,
        'k' => params.include_ok_points = true,
        _ => {}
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
        let chars: Vec<char> = arg.chars().collect_vec();
        let mut j = 1usize;
        while j < chars.len() {
            let c = chars[j];
            match c {
                '?' => usage(&cmd, 0),
                'e' | 'v' | 'D' | 'O' | 'Q' | 'k' => {
                    apply_flag(params, c);
                    j += 1;
                }
                'o' | 'm' | 's' | 'r' | 'c' | 'C' | 'b' | 't' | 'a' | 'h' | 'z' | 'd' => {
                    let rest: String = chars[j + 1..].iter().copied().collect_string();
                    let optarg = if !rest.is_empty() {
                        rest
                    } else if i + 1 < argv.len() {
                        i += 1;
                        argv[i].clone()
                    } else {
                        missing_argument(c);
                        j = chars.len();
                        continue;
                    };
                    set_argument(&cmd, params, c, &optarg);
                    j = chars.len();
                }
                _ => unrecognized(&cmd, c),
            }
        }
        i += 1;
    }
    cmd
}

fn process_text(text: &str, name: Option<&str>, params: &Params, out: &mut dyn Write) -> i32 {
    let mut rest = text;
    let mut rv = 0;
    loop {
        let mut warnings = Vec::new();
        let parsed = parse_stream_named_with_warnings(rest, name, &mut warnings);
        for w in &warnings {
            warning(w);
        }
        let stream = match parsed {
            Ok(s) => s,
            Err(e) => {
                if e.kind == ErrorKind::Syntax {
                    parse_error(name.unwrap_or("<stdin>"), &e.msg);
                    rv = 1;
                }
                break;
            }
        };
        let Some(mut graph) = stream.graph else {
            break;
        };
        rest = &rest[stream.resume..];
        let opts = GvMapParams {
            include_ok_points: params.include_ok_points,
            bbox_margin: params.bbox_margin,
            nrandom: params.nrandom,
            nedgep: params.nedgep,
            shore_depth_tol: params.shore_depth_tol,
            maxcluster: params.maxcluster,
            seed: params.seed,
            color_scheme: params.color_scheme,
            color_scheme_str: params.color_scheme_str.clone(),
            color_optimize: params.color_optimize,
            opacity: params.opacity.clone(),
            line_width: params.line_width,
            line_color: params.line_color.clone(),
            plot_edges: params.plot_edges,
            verbose: params.verbose,
            improve_contiguity_n: params.improve_contiguity_n,
            nart: params.nart,
            highlight_cluster: params.highlight_cluster,
            use_clusters: params.use_clusters,
            cluster_method: params.cluster_method,
        };
        if make_map(&mut graph, &opts) != 0 {
            return 1;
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
        Some(name) => bytes = fs::read(name)?,
        None => {
            io::stdin().read_to_end(&mut bytes)?;
        }
    }
    Ok(bytes.iter().map_collect_string(|&b| b as char))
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
    let argv: Vec<String> = env::args().collect_vec();
    let mut params = Params::new();
    let cmd = parse_args(&argv, &mut params);
    let mut target = match params.outfile.take() {
        Some((_, file)) => Target::File(BufWriter::new(file)),
        None => Target::Stdout(BufWriter::new(io::stdout())),
    };
    let mut rv = 0;
    if params.files.is_empty() {
        match read_input(None) {
            Ok(text) => rv = process_text(&text, None, &params, &mut target),
            Err(err) => {
                input_error(&cmd, "<stdin>", &err);
                rv = 1;
            }
        }
    } else {
        let files = params.files.clone();
        for name in files {
            let text = match read_input(Some(&name)) {
                Ok(t) => t,
                Err(err) => {
                    input_error(&cmd, &name, &err);
                    rv = 1;
                    continue;
                }
            };
            rv |= process_text(&text, Some(&name), &params, &mut target);
        }
    }
    ExitCode::from((rv & 0xff) as u8)
}
use graphviz::common::iter::IteratorExt as _;
