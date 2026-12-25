//! Host-only `ir-opt` pass-pipeline driver.

use crate::cli::Options;
use crate::pass_catalog::{self, Stats};
use crate::pipeline::parse_pipeline;
use drawing_ir::model::Module;
use drawing_ir::pass::{
    Anchor, Entry, ExecutionScope, IrPassManager, LayoutPassManager, LayoutProblem, LayoutScope,
    LayoutState, Pass, PassError, Schedule,
};
use drawing_ir::{ContainerView, StorageModule, parse_generic, print_generic};
use std::fs;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const MAX_NESTING: usize = 256;

/// One measured pass execution.
#[derive(Clone, Debug)]
pub struct Timing {
    pub pass: String,
    pub anchor: String,
    pub elapsed: Duration,
}

/// Effects collected while executing a schedule.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub timings: Vec<Timing>,
    pub total: Duration,
    pub stats: Option<Stats>,
}

/// Run a fully parsed invocation.
pub fn run(options: &Options) -> Result<(), String> {
    let input = read_input(options)?;
    let mut module = decode(&input, options)?;

    let outcome = match (&options.pass_pipeline, &options.run_pass) {
        (Some(text), None) => {
            let schedule = parse_pipeline(text)
                .map_err(|error| format!("invalid --pass-pipeline: {error}"))?;
            execute_ir_schedule(&mut module, &schedule, options)?
        }
        (None, Some(name)) => {
            if pass_catalog::is_layout_pass(name) {
                execute_layout(&module, name)?
            } else if pass_catalog::is_ir_pass(name) {
                let schedule = Schedule::new().with_pass(Pass::new(name.clone()));
                execute_ir_schedule(&mut module, &schedule, options)?
            } else {
                return Err(pass_catalog::unknown_pass_message(name));
            }
        }
        _ => return Err("one of --pass-pipeline or --run-pass is required".to_string()),
    };

    if let Some(stats) = outcome.stats {
        eprintln!(
            "stats: ops={} operands={} results={} attrs={} regions={}",
            stats.ops, stats.operands, stats.results, stats.attrs, stats.regions
        );
    }
    if options.dump_timing {
        eprintln!("timing: total_us={}", outcome.total.as_micros());
        for timing in &outcome.timings {
            eprintln!(
                "timing: pass={} anchor={} elapsed_us={}",
                timing.pass,
                timing.anchor,
                timing.elapsed.as_micros()
            );
        }
    }

    let bytes = if options.emit_text {
        print_generic(&module).into_bytes()
    } else {
        StorageModule::from_model(&module)
            .map_err(|error| format!("failed to encode chunk container: {error}"))?
            .to_container()
    };
    write_output(options, &bytes)
}

fn read_input(options: &Options) -> Result<Vec<u8>, String> {
    match &options.input {
        Some(path) => {
            fs::read(path).map_err(|error| format!("failed to read '{}': {error}", path.display()))
        }
        None => {
            let mut bytes = Vec::new();
            std::io::stdin()
                .read_to_end(&mut bytes)
                .map_err(|error| format!("failed to read stdin: {error}"))?;
            Ok(bytes)
        }
    }
}

fn decode(bytes: &[u8], options: &Options) -> Result<Module, String> {
    if options.text_input {
        let text = std::str::from_utf8(bytes)
            .map_err(|error| format!("invalid canonical text (not UTF-8): {error}"))?;
        parse_generic(text).map_err(|error| format!("invalid canonical text: {error}"))
    } else {
        let view = ContainerView::parse(bytes)
            .map_err(|error| format!("invalid chunk container: {error}"))?;
        match drawing_ir::VerifiedModule::from_container(&view) {
            Ok(verified) => Ok(verified.into_module()),
            Err(drawing_ir::VerifiedModuleError::Invalid(errors)) => {
                let details = errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ");
                Err(format!("invalid chunk container: {details}"))
            }
            Err(drawing_ir::VerifiedModuleError::Decode(error)) => {
                Err(format!("invalid chunk container: {error}"))
            }
        }
    }
}

fn write_output(options: &Options, bytes: &[u8]) -> Result<(), String> {
    match &options.output {
        Some(path) => fs::write(path, bytes)
            .map_err(|error| format!("failed to write '{}': {error}", path.display())),
        None => {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(bytes)
                .map_err(|error| format!("failed to write stdout: {error}"))?;
            stdout
                .flush()
                .map_err(|error| format!("failed to flush stdout: {error}"))
        }
    }
}

fn execute_ir_schedule(
    module: &mut Module,
    schedule: &Schedule,
    options: &Options,
) -> Result<Outcome, String> {
    let mut manager = IrPassManager::new();
    pass_catalog::register_ir_passes(&mut manager);
    if options.verify_each {
        manager.set_module_verifier();
        for spec in pass_catalog::IR_PASSES {
            manager.declare_trust_boundary(spec.name);
        }
    }

    let mut timings = Vec::new();
    let started = Instant::now();
    execute_entries(
        &mut manager,
        module,
        &schedule.entries,
        &Anchor::Module,
        options,
        &mut timings,
        0,
    )?;
    let total = started.elapsed();
    let stats = manager.analyses().get::<Stats>("ir.stats").copied();
    Ok(Outcome {
        timings,
        total,
        stats,
    })
}

fn execute_entries(
    manager: &mut IrPassManager,
    module: &mut Module,
    entries: &[Entry],
    anchor: &Anchor,
    options: &Options,
    timings: &mut Vec<Timing>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_NESTING {
        return Err(format!(
            "pass pipeline nesting exceeds {MAX_NESTING} levels"
        ));
    }
    for entry in entries {
        match entry {
            Entry::Pass(pass) => {
                if pass_catalog::is_layout_pass(&pass.name) {
                    return Err(format!(
                        "pass '{}' is layout-level; run it with --run-pass",
                        pass.name
                    ));
                }
                if !pass_catalog::is_ir_pass(&pass.name) {
                    return Err(pass_catalog::unknown_pass_message(&pass.name));
                }
                let started = Instant::now();
                manager
                    .run(
                        module,
                        &Schedule {
                            entries: vec![Entry::Pass(pass.clone())],
                        },
                    )
                    .map_err(|error| error.to_string())?;
                let elapsed = started.elapsed();
                timings.push(Timing {
                    pass: pass.name.clone(),
                    anchor: anchor_name(anchor),
                    elapsed,
                });
                if options.print_ir_after_all {
                    eprintln!(
                        "// after pass '{}' (anchor {})",
                        pass.name,
                        anchor_name(anchor)
                    );
                    eprint!("{}", print_generic(module));
                }
            }
            Entry::Nested {
                anchor: requested,
                schedule,
            } => {
                let children = module.anchor_children(requested.kind());
                for child in &children {
                    let mut failure = None;
                    let entered = module.with_anchor(child, &mut |sub| match execute_entries(
                        manager,
                        sub,
                        &schedule.entries,
                        child,
                        options,
                        timings,
                        depth + 1,
                    ) {
                        Ok(()) => Ok(()),
                        Err(message) => {
                            failure = Some(message);
                            Err(PassError::Failed {
                                pass: "ir-opt".to_string(),
                                message: "nested schedule failed".to_string(),
                            })
                        }
                    });
                    match entered {
                        Ok(true) => {}
                        Ok(false) => continue,
                        Err(error) => {
                            return Err(failure.unwrap_or_else(|| error.to_string()));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn execute_layout(module: &Module, name: &str) -> Result<Outcome, String> {
    let mut manager = LayoutPassManager::new();
    pass_catalog::register_layout_passes(&mut manager);
    let mut scope = layout_scope_from(module);
    let started = Instant::now();
    manager
        .run(
            &mut scope,
            &Schedule::new().with_pass(Pass::new(name.to_string())),
        )
        .map_err(|error| error.to_string())?;
    let elapsed = started.elapsed();
    Ok(Outcome {
        timings: vec![Timing {
            pass: name.to_string(),
            anchor: "layout".to_string(),
            elapsed,
        }],
        total: elapsed,
        stats: None,
    })
}

fn layout_scope_from(module: &Module) -> LayoutScope {
    let problem = LayoutProblem::from_diagram_module(module).unwrap_or_default();
    LayoutScope {
        problem,
        state: LayoutState::default(),
    }
}

fn anchor_name(anchor: &Anchor) -> String {
    match anchor {
        Anchor::Module => "module".to_string(),
        Anchor::Page(id) => format!("page:{id}"),
        Anchor::Cluster(id) => format!("cluster:{id}"),
        Anchor::Component(id) => format!("component:{id}"),
    }
}
