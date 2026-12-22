//! `dot` command line interface.
#![allow(
    unfulfilled_lint_expectations,
    reason = "strict disallowed-macros table is only active under CLIPPY_CONF_DIR"
)]
#![expect(
    clippy::disallowed_macros,
    reason = "C's stderr text is the product: usage, errors and warnings exit verbatim (RULEBOOK §1 error model)"
)]
use crate::VERSION;
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::cgraph::parser::{ErrorKind, parse_stream_named_with_warnings_opts};
use crate::gvc::{self, Engine, LayoutFailure};
use std::io;
use std::io::Read;
use std::io::Write;
const CMD_NAME: &str = "dot";
const EXIT_USAGE: i32 = 1;
#[derive(Clone, Debug, PartialEq)]
pub struct FdpParams {
    pub use_grid: bool,
    pub use_new: bool,
    pub num_iters: i32,
    pub unscaled: i32,
    pub c: f64,
    pub tfact: f64,
    pub t0: f64,
    pub mlimit: f64,
}
impl Default for FdpParams {
    fn default() -> Self {
        FdpParams {
            use_grid: true,
            use_new: true,
            num_iters: -1,
            unscaled: 50,
            c: 0.0,
            tfact: 1.0,
            t0: -1.0,
            mlimit: f64::INFINITY,
        }
    }
}
fn set_fdp_double(current: &mut f64, value: &str) -> Result<(), ()> {
    match crate::common::strconv::c_strtod(value) {
        Some((d, _)) => {
            *current = d;
            Ok(())
        }
        None => Err(()),
    }
}
fn set_fdp_int(current: &mut i32, value: &str) -> Result<(), ()> {
    match crate::common::strconv::c_strtol(value) {
        Some(v) => {
            *current = v as i32;
            Ok(())
        }
        None => Err(()),
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub engine: Option<String>,
    pub format: String,
    pub graph_attrs: Vec<(String, String)>,
    pub node_attrs: Vec<(String, String)>,
    pub edge_attrs: Vec<(String, String)>,
    pub no_layout: u8,
    pub outfile: Option<String>,
    pub auto_outfile: bool,
    pub files: Vec<String>,
    pub filepath: Option<String>,
    pub plugin_graph: bool,
    pub verbose: bool,
    pub reduce: bool,
    pub psinputscale: f64,
    pub fdp: FdpParams,
    pub y_invert: bool,
}
impl Default for Options {
    fn default() -> Self {
        Options {
            engine: None,
            format: "dot".to_string(),
            graph_attrs: Vec::new(),
            node_attrs: Vec::new(),
            edge_attrs: Vec::new(),
            no_layout: 0,
            outfile: None,
            auto_outfile: false,
            files: Vec::new(),
            filepath: None,
            plugin_graph: false,
            verbose: false,
            reduce: false,
            psinputscale: 0.0,
            fdp: FdpParams::default(),
            y_invert: false,
        }
    }
}
fn version_banner() -> String {
    format!(
        "{CMD_NAME} - graphviz version {VERSION} ({})",
        crate::BUILD_DATE
    )
}
fn usage_message(argv0: Option<&str>) -> String {
    let argv0 = argv0.unwrap_or(CMD_NAME);
    format!(
        concat!(
            "Usage: {} [-Vv?] [-(GNEA)name=val] [-(KTlso)<val>] <dot files>\n",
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
        ),
        argv0
    )
}
fn usage_error(argv0: &str, message: &str) -> String {
    let mut err = String::from(message);
    err.push_str(&usage_message(Some(argv0)));
    err
}
fn unrecognized_option_error(argv0: &str, flag: Option<char>) -> String {
    let Some(c) = flag else {
        return usage_error(argv0, &format!("Error: {CMD_NAME}: option -"));
    };
    usage_error(
        argv0,
        &format!("Error: {CMD_NAME}: option -{c} unrecognized\n\n"),
    )
}
fn missing_argument_error(argv0: &str, flag: char) -> String {
    usage_error(argv0, &format!("Missing argument for -{flag} flag\n"))
}
fn split_def(dcl: &str) -> (String, String) {
    match dcl.split_once('=') {
        Some((name, val)) => (name.to_string(), val.to_string()),
        None => (dcl.to_string(), "true".to_string()),
    }
}
fn atoi(s: &str) -> i32 {
    let body = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\u{0B}');
    let negative = body.starts_with('-');
    let digits = body
        .strip_prefix('-')
        .or_else(|| body.strip_prefix('+'))
        .unwrap_or(body);
    let mut acc = 0i64;
    for b in digits.bytes() {
        let d = match b {
            b'0'..=b'9' => i64::from(b - b'0'),
            _ => break,
        };
        acc = if negative {
            acc.saturating_mul(10).saturating_sub(d)
        } else {
            acc.saturating_mul(10).saturating_add(d)
        };
    }
    acc as i32
}
fn take_value(rest: &str, args: &[String], i: &mut usize) -> Option<String> {
    if !rest.is_empty() {
        return Some(rest.to_string());
    }
    let next = args.get(*i + 1)?;
    if next.is_empty() || next.starts_with('-') {
        return None;
    }
    *i += 1;
    Some(next.clone())
}
enum Termination {
    Version,
    Help,
    Format(String),
    Engine(String),
}
fn apply_flags(
    body: &str,
    args: &[String],
    i: &mut usize,
    opts: &mut Options,
    argv0: &str,
    warnings: &mut Vec<String>,
) -> Result<Option<Termination>, String> {
    if body.is_empty() {
        return Err(unrecognized_option_error(argv0, None));
    }
    let c = body.chars().next().expect("non-empty body checked above");
    let rest = &body[c.len_utf8()..];
    match c {
        'G' | 'N' | 'E' | 'A' => {
            if rest.is_empty() {
                return Err(missing_argument_error(argv0, c));
            }
            let (name, val) = split_def(rest);
            if c == 'G' {
                opts.graph_attrs.push((name, val));
            } else if c == 'N' {
                opts.node_attrs.push((name, val));
            } else if c == 'E' {
                opts.edge_attrs.push((name, val));
            } else {
                opts.graph_attrs.push((name.clone(), val.clone()));
                opts.node_attrs.push((name.clone(), val.clone()));
                opts.edge_attrs.push((name, val));
            }
            return Ok(None);
        }
        'T' => {
            let val =
                take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'T'))?;
            if !is_known_device(&val) {
                return Ok(Some(Termination::Format(val)));
            }
            opts.format = val;
            return Ok(None);
        }
        'K' => {
            let val =
                take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'K'))?;
            if Engine::parse(&val).is_none() {
                return Ok(Some(Termination::Engine(val)));
            }
            opts.engine = Some(val);
            return Ok(None);
        }
        'o' => {
            let val =
                take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'o'))?;
            opts.outfile = Some(val);
            return Ok(None);
        }
        'l' => {
            take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'l'))?;
            return Ok(None);
        }
        'n' => {
            let level = if rest.is_empty() {
                1
            } else {
                let v = atoi(rest);
                if v <= 0 {
                    return Err(usage_error(
                        argv0,
                        &format!("Error: Invalid parameter \"{rest}\" for -n flag\n"),
                    ));
                }
                v
            };
            opts.no_layout = u8::try_from(level).unwrap_or(u8::MAX);
            return Ok(None);
        }
        's' => {
            if rest.is_empty() {
                opts.psinputscale = 72.0;
                return Ok(None);
            }
            let v = crate::common::strconv::c_strtod(rest)
                .map(|(v, _)| v)
                .unwrap_or(0.0);
            if v < 0.0 {
                return Err(usage_error(
                    argv0,
                    &format!("Invalid parameter \"{rest}\" for -s flag\n"),
                ));
            }
            opts.psinputscale = if v == 0.0 { 72.0 } else { v };
            return Ok(None);
        }
        'v' => {
            opts.verbose = verbose_of_v_body(rest);
            return Ok(None);
        }
        'q' => {
            if !rest.is_empty() && atoi(rest) <= 0 {
                warnings.push(format!(
                    "Invalid parameter \"{rest}\" for -q flag - ignored\n"
                ));
            }
            return Ok(None);
        }
        'L' => {
            let bad = |flag_body: &str| {
                usage_error(
                    argv0,
                    &format!("Error: bad value in flag -L{flag_body} - ignored\n"),
                )
            };
            let letter = match rest.chars().next() {
                Some(c) => c,
                None => {
                    warnings.push("Warning: unknown flag -L - ignored\n".to_string());
                    return Ok(None);
                }
            };
            let value = &rest[letter.len_utf8()..];
            let fdp = &mut opts.fdp;
            match letter {
                'g' => fdp.use_grid = false,
                'O' => fdp.use_new = false,
                'm' => {
                    set_fdp_double(&mut fdp.mlimit, value)
                        .map_err(|_| bad(&format!("{letter}{value}")))?;
                }
                'n' => {
                    set_fdp_int(&mut fdp.num_iters, value)
                        .map_err(|_| bad(&format!("{letter}{value}")))?;
                }
                'U' => {
                    set_fdp_int(&mut fdp.unscaled, value)
                        .map_err(|_| bad(&format!("{letter}{value}")))?;
                }
                'C' => {
                    set_fdp_double(&mut fdp.c, value)
                        .map_err(|_| bad(&format!("{letter}{value}")))?;
                }
                'T' => {
                    if let Some(star) = value.strip_prefix('*') {
                        set_fdp_double(&mut fdp.tfact, star).map_err(|_| bad(value))?;
                    } else {
                        set_fdp_double(&mut fdp.t0, value)
                            .map_err(|_| bad(&format!("{letter}{value}")))?;
                    }
                }
                _ => {
                    warnings.push(format!("Warning: unknown flag -L{rest} - ignored\n"));
                }
            }
            return Ok(None);
        }
        'x' => {
            opts.reduce = true;
            return Ok(None);
        }
        'y' => {
            opts.y_invert = true;
            return Ok(None);
        }
        'O' => {
            opts.auto_outfile = true;
            return Ok(None);
        }
        'P' => {
            opts.plugin_graph = true;
            return Ok(None);
        }
        'c' => {
            return Ok(None);
        }
        _ => Err(unrecognized_option_error(argv0, Some(c))),
    }
}
fn verbose_of_v_body(rest: &str) -> bool {
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        atoi(rest) != 0
    } else {
        true
    }
}
fn verbose_pre_pass(args: &[String]) -> bool {
    args.iter()
        .take_while(|a| a.as_str() != "--")
        .filter(|a| a.strip_prefix('-').is_some_and(|b| b.starts_with('v')))
        .fold(false, |_, a| verbose_of_v_body(&a[2..]))
}
fn config_pre_pass(args: &[String]) -> bool {
    args.iter()
        .skip(1)
        .take_while(|a| a.as_str() != "--")
        .any(|a| a.as_bytes().starts_with(b"-c"))
}
// Graphviz installs its engine commands (neato/fdp/...) as the same binary
// reached through different argv[0] names.  Mirror that for compatibility
// wrappers while an explicit -K or the graph's layout attribute still wins.
fn argv0_default_engine(argv0: &str) -> Option<&'static str> {
    let base = std::path::Path::new(argv0).file_name()?.to_str()?;
    if base == "dot" {
        return None;
    }
    crate::gvc::Engine::parse(base).map(crate::gvc::Engine::name)
}
fn scan_args(
    argv: &[String],
    warnings: &mut Vec<String>,
) -> Result<(Options, Option<Termination>), String> {
    let mut opts = Options::default();
    let argv0 = argv.first().map(String::as_str).unwrap_or(CMD_NAME);
    if let Some(engine) = argv0_default_engine(argv0) {
        opts.engine = Some(engine.to_string());
    }
    let args: &[String] = if argv.is_empty() { &[] } else { &argv[1..] };
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--" {
            opts.files.extend(args[i + 1..].iter().cloned());
            break;
        }
        if arg.starts_with("-V") || arg == "--version" {
            return Ok((opts, Some(Termination::Version)));
        }
        if arg.starts_with("-?") || arg == "--help" {
            return Ok((opts, Some(Termination::Help)));
        }
        if let Some(path) = arg.strip_prefix("--filepath=") {
            opts.filepath = Some(path.to_string());
            i += 1;
            continue;
        }
        if let Some(body) = arg.strip_prefix('-') {
            if let Some(termination) = apply_flags(body, args, &mut i, &mut opts, argv0, warnings)?
            {
                return Ok((opts, Some(termination)));
            }
        } else {
            opts.files.push(arg.to_string());
        }
        i += 1;
    }
    Ok((opts, None))
}
pub fn parse_args(argv: &[String]) -> Result<Options, String> {
    scan_args(argv, &mut Vec::new()).map(|(opts, _)| opts)
}
const AGERR: i32 = 1;
pub const REFERENCE_DEVICES: &str = concat!(
    " canon cmap cmapx cmapx_np dot dot_json eps fig gv imap imap_np ismap",
    " json json0 pic plain plain-ext pov ps ps2 svg svg_inline svgz tk",
    " vt vt-24bit vt-4up vt-6up vt-8up vt-8up2 xdot xdot1.2 xdot1.4 xdot_json",
);
fn eprint_raw(text: &str) {
    crate::common::raw_stderr(text);
}
fn is_known_device(format: &str) -> bool {
    gvc::device_plugin_loadable(format)
}
enum Input {
    File(String),
    Stdin,
}
fn strerror(e: &std::io::Error) -> String {
    let text = e.to_string();
    match e.raw_os_error() {
        Some(code) => match text.rfind(&format!(" (os error {code})")) {
            Some(at) => text[..at].to_string(),
            None => text,
        },
        None => text,
    }
}
fn read_input(input: &Input) -> Result<Vec<u8>, String> {
    match input {
        Input::Stdin => {
            let mut bytes = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut bytes);
            Ok(bytes)
        }
        Input::File(name) => {
            let mut file = std::fs::File::open(name).map_err(|e| strerror(&e))?;
            let mut bytes = Vec::new();
            let _ = file.read_to_end(&mut bytes);
            Ok(bytes)
        }
    }
}
fn apply_global_defs(g: &mut Graph, opts: &Options) {
    for (name, val) in &opts.graph_attrs {
        g.cmd_graph_attrs.push((name.clone(), val.clone()));
        let old = g.attrs.graph.get(name).map(str::to_string);
        g.attrs.graph.set(name, val);
        if g.attrs.own.get(name).is_none() {
            g.attrs.own.set(name, val);
        }
        for path in g.all_graph_paths() {
            let sub = g.subgraph_mut(&path);
            let cur = sub.attrs.own.get(name).map(str::to_string);
            if cur.is_none() || cur == old {
                sub.attrs.own.set(name, val);
            }
        }
    }
    for (name, val) in &opts.node_attrs {
        let old = g.attrs.node.get(name).map(str::to_string);
        g.attrs.node.set(name, val);
        let ids: Vec<NodeId> = g.iter_nodes().map_collect(|(id, _)| id);
        for id in ids {
            let cur = g.node(id).attrs.get(name).map(str::to_string);
            if cur.is_none() || cur == old {
                g.node_mut(id).attrs.set(name, val);
            }
        }
    }
    for (name, val) in &opts.edge_attrs {
        let old = g.attrs.edge.get(name).map(str::to_string);
        g.attrs.edge.set(name, val);
        for i in 0..g.edges.len() {
            let cur = g.edges[i].attrs.get(name).map(str::to_string);
            if cur.is_none() || cur == old {
                g.edges[i].attrs.set(name, val);
            }
        }
    }
}
struct OutTarget {
    file: Option<std::fs::File>,
    diverted: bool,
}
impl OutTarget {
    fn new() -> OutTarget {
        OutTarget {
            file: None,
            diverted: false,
        }
    }
}
fn auto_output_filename(input: Option<&str>, graph_index: usize, format: &str) -> String {
    let mut name = String::from(input.unwrap_or("noname.gv"));
    if graph_index > 0 {
        name.push('.');
        name.push_str(&(graph_index + 1).to_string());
    }
    name.push('.');
    let src = format.as_bytes();
    let mut src_end = src.len();
    let mut q = src.len();
    loop {
        if q < src.len() && src[q] == b':' {
            name.push_str(&format[q + 1..src_end]);
            name.push('.');
            src_end = q;
        }
        if q == 0 {
            name.push_str(&format[..src_end]);
            break;
        }
        q -= 1;
    }
    name
}
#[cfg(feature = "svgz")]
fn render_job(job: &crate::gvc::Job, g: &mut Graph, sink: &mut dyn Write) -> io::Result<()> {
    if job.format == crate::gvc::Format::Svgz {
        let mut gz = crate::render::svgz::GzWriter::new(sink)?;
        let rendered = job.render(g, &mut gz);
        match gz.finish() {
            Ok(()) => rendered,
            Err(e) => Err(e),
        }
    } else {
        job.render(g, sink)
    }
}
#[cfg(not(feature = "svgz"))]
fn render_job(job: &crate::gvc::Job, g: &mut Graph, sink: &mut dyn Write) -> io::Result<()> {
    job.render(g, sink)
}
fn layout_and_render(
    g: &mut Graph,
    opts: &Options,
    out: &mut OutTarget,
    input_name: Option<&str>,
    graph_index: usize,
    subgraph_layouts: bool,
) -> bool {
    let mut reported = false;
    let engine = match g.attr(&[], AttrCat::Graph, "layout") {
        Some(name) => match Engine::parse(name) {
            Some(engine) => engine,
            None => {
                eprintln!(
                    "Error: Layout type: \"{name}\" not recognized. Use one of:{}",
                    gvc::layout_plugin_list()
                );
                return true;
            }
        },
        None => Engine::parse(opts.engine.as_deref().unwrap_or("dot")).expect("validated -K"),
    };
    let job = gvc::Job {
        engine,
        format: gvc::Format::parse(&opts.format).expect("validated -T"),
        diagnostics: Default::default(),
        y_invert: opts.y_invert,
        subgraph_layouts,
    };
    let mut layout_ctx = crate::layout::LayoutCtx {
        reduce: opts.reduce,
        psinputscale: opts.psinputscale,
        fdp_parms: opts.fdp.clone(),
        ..Default::default()
    };
    match job.layout_with_ctx(g, &mut layout_ctx) {
        Ok(()) => {
            let mut sink = job.diagnostics.borrow_mut();
            use crate::layout::DiagLevel;
            for d in sink.iter() {
                if d.text.is_empty() {
                    continue;
                }
                match d.level {
                    DiagLevel::Err => eprint_raw(&format!("Error: {}", d.text)),
                    DiagLevel::Warn => eprint_raw(&format!("Warning: {}", d.text)),
                    DiagLevel::Raw => eprint_raw(&d.text),
                }
            }
            let had_err = sink.reset() == Some(DiagLevel::Err);
            if had_err {
                reported = true;
            }
            drop(sink);
            if had_err {
                return true;
            }
        }
        Err(LayoutFailure::Nop(nop)) => {
            use crate::layout::DiagLevel;
            for (level, text) in &nop.pre {
                if text.is_empty() {
                    continue;
                }
                match level {
                    DiagLevel::Err => eprint_raw(&format!("Error: {text}")),
                    DiagLevel::Warn => eprint_raw(&format!("Warning: {text}")),
                    DiagLevel::Raw => eprint_raw(text),
                }
            }
            for text in nop.port_warnings {
                eprint_raw(&format!("Warning: {text}\n"));
            }
            if let Some((node, graph)) = &nop.no_pos {
                eprint_raw(&format!(
                    "Error: node {node} in graph {graph} has no position\n"
                ));
                eprint_raw("as required by the -n flag\n");
            }
            job.diagnostics.borrow_mut().reset();
            reported = true;
            let _ = reported;
            return true;
        }
        Err(LayoutFailure::Unimplemented(engine)) => {
            eprintln!(
                "Error: layout engine \"{engine}\" is not implemented in this build (implemented: {})",
                gvc::implemented_engines()
            );
            return true;
        }
        Err(LayoutFailure::UnimplementedFeature { feature, anchor }) => {
            eprintln!("Error: {feature} is not implemented in this build ({anchor})");
            return true;
        }
        Err(LayoutFailure::Aborted { message, anchor: _ }) => {
            eprint!("Error: {message}");
            return true;
        }
    }
    let mut stdout = std::io::stdout().lock();
    let auto_name = if opts.auto_outfile {
        Some(auto_output_filename(input_name, graph_index, &opts.format))
    } else {
        None
    };
    let mut auto_file: std::fs::File;
    let to_file = auto_name.is_none() && opts.outfile.is_some() && !out.diverted;
    let name = auto_name
        .as_deref()
        .or_else(|| opts.outfile.as_deref().filter(|_| to_file));
    let sink: &mut dyn Write = if let Some(name) = name {
        if auto_name.is_some() {
            match std::fs::File::create(name) {
                Ok(f) => auto_file = f,
                Err(e) => {
                    eprintln!(
                        "Error: Could not open \"{name}\" for writing : {}",
                        strerror(&e)
                    );
                    return true;
                }
            }
            &mut auto_file
        } else {
            if out.file.is_none() {
                match std::fs::File::create(name) {
                    Ok(f) => out.file = Some(f),
                    Err(e) => {
                        eprintln!(
                            "Error: Could not open \"{name}\" for writing : {}",
                            strerror(&e)
                        );
                        return true;
                    }
                }
            }
            out.file.as_mut().expect("just opened")
        }
    } else {
        &mut stdout
    };
    let rendered = render_job(&job, g, sink);
    {
        let mut sink = job.diagnostics.borrow_mut();
        use crate::layout::DiagLevel;
        for d in sink.iter() {
            if d.text.is_empty() {
                continue;
            }
            match d.level {
                DiagLevel::Err => eprint_raw(&format!("Error: {}", d.text)),
                DiagLevel::Warn => eprint_raw(&format!("Warning: {}", d.text)),
                DiagLevel::Raw => eprint_raw(&d.text),
            }
        }
        if sink.reset() == Some(DiagLevel::Err) {
            reported = true;
        }
    }
    if let Err(e) = rendered {
        eprintln!("Error: {e}");
        reported = true;
    }
    if to_file {
        out.file = None;
        out.diverted = true;
    }
    reported
}
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "internal error".to_string()
    }
}
pub fn run(argv: &[String]) -> i32 {
    run_with_options(argv, false)
}
pub fn run_with_options(argv: &[String], subgraph_layouts: bool) -> i32 {
    let mut args = argv.to_vec();
    let mut enabled = subgraph_layouts;
    if let Some(pos) = args.iter().position(|a| a == "--subgraph-layouts") {
        args.remove(pos);
        enabled = true;
    }
    #[allow(
        clippy::disallowed_methods,
        reason = "CLI startup boundary reads the opt-in subgraph_layouts toggle once before parsing"
    )]
    let env_enabled = std::env::var("GRAPHVIZ_RS_SUBGRAPH_LAYOUTS")
        .map(|v| {
            matches!(
                v.as_str(),
                "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"
            )
        })
        .unwrap_or(false);
    if !enabled && env_enabled {
        enabled = true;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(&args, enabled)));
    std::panic::set_hook(previous);
    match result {
        Ok(code) => code,
        Err(payload) => {
            let message = panic_message(payload.as_ref());
            eprintln!("Error: {}", message.trim_end_matches('\n'));
            1
        }
    }
}
fn run_inner(argv: &[String], subgraph_layouts: bool) -> i32 {
    #[expect(
        clippy::disallowed_methods,
        reason = "C utils.c GV_FILE_PATH refusal is a one-shot CLI process-boundary check"
    )]
    let file_path_set = std::env::var_os("GV_FILE_PATH").is_some();
    if file_path_set {
        crate::common::raw_stderr(
            "$GV_FILE_PATH environment variable set; exiting\n\nThis sandboxing mechanism is no longer supported\n",
        );
        return EXIT_USAGE;
    }
    crate::common::rng::reset_process_streams();

    let argv0 = argv.first().map(String::as_str);
    let mut warnings = Vec::new();
    let scanned = scan_args(&argv, &mut warnings);
    if verbose_pre_pass(&argv) {
        eprintln!("{}", version_banner());
    }
    if config_pre_pass(&argv) {
        return 0;
    }
    if !warnings.is_empty() {
        let mut err = io::stderr().lock();
        for warning in &warnings {
            let _ = write!(err, "{warning}");
        }
    }
    let (opts, termination) = match scanned {
        Ok(ok) => ok,
        Err(err) => {
            eprint!("{err}");
            return EXIT_USAGE;
        }
    };
    crate::common::set_filepath(opts.filepath.as_deref());
    match termination {
        Some(Termination::Version) => {
            eprintln!("{}", version_banner());
            return 0;
        }
        Some(Termination::Help) => {
            print!("{}", usage_message(argv0));
            return 0;
        }
        Some(Termination::Format(val)) => {
            eprintln!(
                "Format: \"{val}\" not recognized. Use one of:{}",
                gvc::plugin_list(&val)
            );
            return 1;
        }
        Some(Termination::Engine(val)) => {
            eprintln!("There is no layout engine support for \"{val}\"");
            eprintln!(" Use one of:{}", gvc::layout_plugin_list());
            return 1;
        }
        None => {}
    }
    let inputs: Vec<Input> = if opts.files.is_empty() {
        vec![Input::Stdin]
    } else {
        opts.files.iter().map_collect(|f| Input::File(f.clone()))
    };
    let mut graphviz_errors: i32 = 0;
    let mut max_err: i32 = 0;
    let mut rc: i32 = 0;
    let mut out = OutTarget::new();
    if opts.plugin_graph {
        let mut graph = crate::plugins::plugin_graph();
        apply_global_defs(&mut graph, &opts);
        if layout_and_render(
            &mut graph,
            &opts,
            &mut out,
            Some("'<internal>'"),
            0,
            subgraph_layouts,
        ) {
            max_err = max_err.max(AGERR);
        }
        if crate::common::take_max_error() {
            max_err = max_err.max(AGERR);
        }
        rc = rc.max(max_err);
        return rc.max(graphviz_errors);
    }
    for input in &inputs {
        let name = match input {
            Input::File(name) => name.as_str(),
            Input::Stdin => "<stdin>",
        };
        let input_name = match input {
            Input::File(name) => Some(name.as_str()),
            Input::Stdin => None,
        };
        let mut graph_index: usize = 0;
        let bytes = match read_input(input) {
            Ok(bytes) => bytes,
            Err(err) => {
                let _ = writeln!(
                    io::stderr().lock(),
                    "Error: {CMD_NAME}: can't open {name}: {err}"
                );
                graphviz_errors += 1;
                max_err = max_err.max(AGERR);
                continue;
            }
        };
        let src: String = bytes.iter().map_collect_string(|&b| b as char);
        let mut rest = src.as_str();
        loop {
            let mut graph_warnings = Vec::new();
            let parsed = parse_stream_named_with_warnings_opts(
                rest,
                Some(name),
                &mut graph_warnings,
                subgraph_layouts,
            );
            for w in &graph_warnings {
                eprint_raw(&format!("Warning: {w}"));
            }
            let stream = match parsed {
                Ok(stream) => stream,
                Err(e) => {
                    match e.kind {
                        ErrorKind::Syntax => {
                            let _ = write!(io::stderr().lock(), "Error: {name}: ");
                            eprint_raw(&format!("{}\n", e.msg));
                            max_err = max_err.max(AGERR);
                        }
                        ErrorKind::NoGraph => {}
                    }
                    break;
                }
            };
            let Some(mut graph) = stream.graph else { break };
            rest = &rest[stream.resume..];
            crate::common::begin_graph_epoch();
            apply_global_defs(&mut graph, &opts);
            if layout_and_render(
                &mut graph,
                &opts,
                &mut out,
                input_name,
                graph_index,
                subgraph_layouts,
            ) {
                max_err = max_err.max(AGERR);
            }
            graph_index += 1;
            if crate::common::take_max_error() {
                max_err = max_err.max(AGERR);
            }
            rc = rc.max(max_err);
            max_err = 0;
        }
    }
    rc.max(graphviz_errors.saturating_add(max_err))
}
use crate::common::iter::IteratorExt as _;
