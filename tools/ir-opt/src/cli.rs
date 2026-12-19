//! Minimal zero-dependency command-line parsing for `ir-opt`.

use std::path::PathBuf;

/// Fully resolved invocation options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
    /// Read canonical text instead of the chunk container.
    pub text_input: bool,
    /// Write canonical text instead of the chunk container.
    pub emit_text: bool,
    pub pass_pipeline: Option<String>,
    pub run_pass: Option<String>,
    pub print_ir_after_all: bool,
    pub verify_each: bool,
    pub dump_timing: bool,
}

pub enum Action {
    Run(Options),
    Help,
    Version,
}

/// Parse arguments (excluding the program name).
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Action, String> {
    let mut options = Options::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        let (flag, inline) = if arg.starts_with("--") {
            match arg.split_once('=') {
                Some((flag, value)) => (flag, Some(value.to_string())),
                None => (arg.as_str(), None),
            }
        } else {
            (arg.as_str(), None)
        };
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            args.next()
                .ok_or_else(|| format!("option '{name}' requires a value"))
        };
        match flag {
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "--text" => options.text_input = true,
            "--emit-text" => options.emit_text = true,
            "--print-ir-after-all" => options.print_ir_after_all = true,
            "--verify-each" => options.verify_each = true,
            "--dump-timing" => options.dump_timing = true,
            "-i" | "--input" => {
                let path = value(flag)?;
                set_once(&mut options.input, PathBuf::from(path), "input")?;
            }
            "-o" | "--output" => {
                let path = value(flag)?;
                set_once(&mut options.output, PathBuf::from(path), "output")?;
            }
            "--pass-pipeline" => {
                let text = value(flag)?;
                set_once(&mut options.pass_pipeline, text, "--pass-pipeline")?;
            }
            "--run-pass" => {
                let name = value(flag)?;
                set_once(&mut options.run_pass, name, "--run-pass")?;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option '{other}' (try --help)"));
            }
            positional => {
                set_once(&mut options.input, PathBuf::from(positional), "input")?;
            }
        }
    }
    if options.pass_pipeline.is_some() && options.run_pass.is_some() {
        return Err("--pass-pipeline and --run-pass are mutually exclusive".to_string());
    }
    if options.pass_pipeline.is_none() && options.run_pass.is_none() {
        return Err("one of --pass-pipeline or --run-pass is required".to_string());
    }
    Ok(Action::Run(options))
}

fn set_once<T>(slot: &mut Option<T>, value: T, what: &str) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("{what} given more than once"));
    }
    *slot = Some(value);
    Ok(())
}

pub const HELP: &str = "\
ir-opt - pass-pipeline driver over Drawing IR chunk containers (T-073)

USAGE:
    ir-opt (--pass-pipeline <TEXT> | --run-pass <NAME>) [OPTIONS] [INPUT]

INPUT/OUTPUT:
    [INPUT], -i, --input <PATH>   chunk container (default: stdin)
    -o, --output <PATH>           chunk container output (default: stdout)
    --text                        read canonical text instead of a container
    --emit-text                   write canonical text instead of a container

PASSES:
    --pass-pipeline <TEXT>        recursive schedule, e.g.
                                  'module(noop, page(stats), cluster(count))'
    --run-pass <NAME>             run one pass; layout phase names are accepted
                                  (e.g. rank, route, layout-noop)

DEBUG:
    --print-ir-after-all          print canonical IR to stderr after each pass
    --verify-each                 verify the module after every executed pass
    --dump-timing                 print deterministic timing lines to stderr

    -h, --help                    print this help
    -V, --version                 print the version

The tool is host-only and is not part of the wasm/web build.
";
