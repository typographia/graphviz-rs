//! Render a non-DOT text dialect input to SVG.
//!
//! Used by the dialect conformance harness (`tools/conformance/run.py`) and
//! handy for manual spot checks.  Batch mode reads a TSV manifest with
//! `frontend<TAB>input<TAB>output` records and reports
//! `frontend<TAB>input<TAB>ok|parse_err|render_err|panic<TAB>message` lines.

use std::fs;
use std::io::{self, BufRead, Write};

fn parse(frontend: &str, source: &str) -> Result<drawing_ir::Module, String> {
    // Without any `text-*` feature every arm below is compiled out.
    let _ = (frontend, source);
    match frontend {
        #[cfg(feature = "text-plantuml")]
        "plantuml" | "puml" => graphviz::frontends::plantuml::parse_plantuml_to_module(source)
            .map_err(|e| e.to_string()),
        #[cfg(feature = "text-mermaid")]
        "mermaid" | "mmd" => {
            graphviz::frontends::mermaid::parse_mermaid_to_module(source).map_err(|e| e.to_string())
        }
        #[cfg(feature = "text-d2")]
        "d2" | "d2lang" | "d2-lang" => {
            graphviz::frontends::d2::parse_d2_to_module(source).map_err(|e| e.to_string())
        }
        #[cfg(feature = "text-textusm")]
        "textusm" | "usm" | "text-usm" => {
            graphviz::frontends::textusm::parse_textusm_to_module(source).map_err(|e| e.to_string())
        }
        other => Err(format!("unsupported frontend in this build: {other}")),
    }
}

fn render(frontend: &str, module: &drawing_ir::Module) -> Result<String, String> {
    // Without any `text-*` feature every arm below is compiled out.
    let _ = (frontend, module);
    match frontend {
        #[cfg(feature = "text-plantuml")]
        "plantuml" | "puml" => graphviz::frontends::plantuml::render_diagram_module_svg(module)
            .map_err(|e| e.to_string()),
        #[cfg(feature = "text-mermaid")]
        "mermaid" | "mmd" => {
            graphviz::frontends::mermaid::render_preview_svg(module).map_err(|e| e.to_string())
        }
        #[cfg(feature = "text-d2")]
        "d2" | "d2lang" | "d2-lang" => {
            graphviz::frontends::d2::render_diagram_module_svg(module).map_err(|e| e.to_string())
        }
        #[cfg(feature = "text-textusm")]
        "textusm" | "usm" | "text-usm" => {
            graphviz::frontends::textusm::render_diagram_module_svg(module)
                .map_err(|e| e.to_string())
        }
        other => Err(format!("unsupported frontend in this build: {other}")),
    }
}

fn sanitize(message: &str) -> String {
    message.replace(['\t', '\n', '\r'], " ")
}

fn scene_family(frontend: &str, module: &drawing_ir::Module) -> &'static str {
    // Without any `text-*` feature every arm below is compiled out.
    let _ = (frontend, module);
    match frontend {
        #[cfg(feature = "text-plantuml")]
        "plantuml" | "puml" => graphviz::dialect::plantuml::scene(module).family.as_str(),
        #[cfg(feature = "text-mermaid")]
        "mermaid" | "mmd" => graphviz::dialect::mermaid::scene(module).family.as_str(),
        #[cfg(feature = "text-d2")]
        "d2" | "d2lang" | "d2-lang" => graphviz::dialect::d2::scene(module).family.as_str(),
        _ => "unknown",
    }
}

enum Outcome {
    Ok {
        svg: String,
        family: &'static str,
    },
    ParseErr(String),
    RenderErr {
        message: String,
        family: &'static str,
    },
    Panic(String),
}

fn render_guarded(frontend: &str, source: &str) -> Outcome {
    let parsed =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse(frontend, source))) {
            Ok(Ok(module)) => module,
            Ok(Err(e)) => return Outcome::ParseErr(e),
            Err(payload) => return Outcome::Panic(panic_message(payload)),
        };
    let family = scene_family(frontend, &parsed);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(frontend, &parsed))) {
        Ok(Ok(svg)) => Outcome::Ok { svg, family },
        Ok(Err(e)) => Outcome::RenderErr { message: e, family },
        Err(payload) => Outcome::Panic(panic_message(payload)),
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "panic".to_string())
}

fn run_one(frontend: &str, input: &str, output: &str) {
    let source = match fs::read_to_string(input) {
        Ok(source) => source,
        Err(e) => {
            println!(
                "{frontend}\t{input}\tio_err\t{}",
                sanitize(&format!("read: {e}"))
            );
            return;
        }
    };
    match render_guarded(frontend, &source) {
        Outcome::Ok { svg, family } => {
            if let Some(parent) = std::path::Path::new(output).parent()
                && let Err(e) = fs::create_dir_all(parent)
            {
                println!(
                    "{frontend}\t{input}\tio_err\t{}\t{family}",
                    sanitize(&format!("mkdir: {e}"))
                );
                return;
            }
            match fs::write(output, svg) {
                Ok(()) => println!("{frontend}\t{input}\tok\t\t{family}"),
                Err(e) => println!(
                    "{frontend}\t{input}\tio_err\t{}\t{family}",
                    sanitize(&format!("write: {e}"))
                ),
            }
        }
        Outcome::ParseErr(message) => {
            println!(
                "{frontend}\t{input}\tparse_err\t{}\tunknown",
                sanitize(&message)
            )
        }
        Outcome::RenderErr { message, family } => {
            println!(
                "{frontend}\t{input}\trender_err\t{}\t{family}",
                sanitize(&message)
            )
        }
        Outcome::Panic(message) => {
            println!(
                "{frontend}\t{input}\tpanic\t{}\tunknown",
                sanitize(&message)
            )
        }
    }
}

fn print_capabilities() {
    for capability in graphviz::dialect::capabilities() {
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            capability.dialect,
            capability.family.as_str(),
            capability.layout_plugin,
            capability.layout_status,
            capability.layout_invariant,
            capability.style_resolver,
            capability.emitter
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--capabilities" {
        print_capabilities();
        return;
    }
    if args.len() == 2 && args[0] == "--manifest" {
        let file = fs::File::open(&args[1]).expect("open manifest");
        for line in io::BufReader::new(file).lines() {
            let line = line.expect("read manifest");
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split('\t');
            let frontend = parts.next().unwrap_or("");
            let input = parts.next().unwrap_or("");
            let output = parts.next().unwrap_or("");
            run_one(frontend, input, output);
        }
        let _ = io::stdout().flush();
        return;
    }
    if args.len() == 3 {
        let source = fs::read_to_string(&args[2]);
        match source {
            Ok(source) => match render_guarded(&args[0], &source) {
                Outcome::Ok { svg, .. } => {
                    print!("{svg}");
                }
                Outcome::ParseErr(message) => {
                    eprintln!("parse_error: {message}");
                    std::process::exit(1);
                }
                Outcome::RenderErr { message, .. } => {
                    eprintln!("render_error: {message}");
                    std::process::exit(1);
                }
                Outcome::Panic(message) => {
                    eprintln!("panic: {message}");
                    std::process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("read: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    eprintln!("usage: dialect2svg <frontend> <input> | --manifest <tsv> | --capabilities");
    std::process::exit(2);
}
