use drawing_ir::model::{Attr, Module, Operation, Type};
use drawing_ir::pass::{
    Anchor, AnchorKind, AtomicPass, ExecutionScope, Pass, PassContext, PassError, PassManager,
    Schedule,
};
use drawing_ir::{ContainerView, StorageModule, parse_generic, print_generic, semantic_hash};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> TempDir {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ir-opt-test-{}-{unique}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        TempDir { path }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sample_module() -> Module {
    Module::new(vec![
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::str("alpha"))
            .with_result(0, Type::new("diagram.node")),
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("b"))
            .with_attr("label", Attr::str("beta"))
            .with_result(1, Type::new("diagram.node")),
    ])
}

fn container_bytes(module: &Module) -> Vec<u8> {
    StorageModule::from_model(module).unwrap().to_container()
}

fn decode_container(bytes: &[u8]) -> Module {
    ContainerView::parse(bytes).unwrap().to_model().unwrap()
}

fn ir_opt() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ir-opt"))
}

fn run(args: &[&str]) -> Output {
    ir_opt().args(args).output().unwrap()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn pipeline_roundtrip_through_container_is_identity() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    let output = dir.file("out.dirc");
    let module = sample_module();
    fs::write(&input, container_bytes(&module)).unwrap();

    let result = run(&[
        "--pass-pipeline",
        "module(stats, noop)",
        "-o",
        path_str(&output),
        path_str(&input),
    ]);
    assert_success(&result);
    assert!(stderr(&result).contains("stats: ops=2"));

    let decoded = decode_container(&fs::read(&output).unwrap());
    assert_eq!(decoded, module);
}

#[test]
fn invalid_semantic_container_is_rejected_at_decode_boundary() {
    let dir = TempDir::new();
    let input = dir.file("invalid.dirc");
    let invalid = Module::new(vec![
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("bogus", Attr::str("x"))
            .with_result(0, Type::new("diagram.node")),
    ]);
    fs::write(&input, container_bytes(&invalid)).unwrap();
    let result = run(&[
        "--run-pass",
        "noop",
        "-o",
        path_str(&dir.file("out.dirc")),
        path_str(&input),
    ]);
    assert!(!result.status.success());
    let message = stderr(&result);
    assert!(message.contains("invalid chunk container"), "{message}");
    assert!(message.contains("unknown attribute 'bogus'"), "{message}");
}

#[test]
fn unknown_pass_reports_available_names() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    fs::write(&input, container_bytes(&sample_module())).unwrap();

    let result = run(&[
        "--run-pass",
        "does-not-exist",
        "-o",
        path_str(&dir.file("out.dirc")),
        path_str(&input),
    ]);
    assert!(!result.status.success());
    let message = stderr(&result);
    assert!(
        message.contains("unknown pass 'does-not-exist'"),
        "{message}"
    );
    assert!(message.contains("noop"), "{message}");
    assert!(message.contains("rank"), "{message}");
}

#[test]
fn nested_page_and_cluster_schedule_expands_per_anchor() {
    let schedule =
        drawing_ir_opt::pipeline::parse_pipeline("module(touch, page(touch), cluster(touch))")
            .unwrap();

    struct Tree {
        touched: Vec<String>,
        pages: Vec<(String, Vec<String>)>,
        clusters: Vec<(String, Vec<String>)>,
    }

    impl ExecutionScope for Tree {
        fn content_hash(&self) -> u64 {
            let mut hash = 0xcbf29ce484222325u64;
            for byte in self
                .touched
                .iter()
                .flat_map(|value| value.bytes())
                .chain(self.pages.iter().flat_map(|(id, _)| id.bytes()))
                .chain(self.clusters.iter().flat_map(|(id, _)| id.bytes()))
            {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            hash
        }

        fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
            match kind {
                AnchorKind::Module => vec![Anchor::Module],
                AnchorKind::Page => self
                    .pages
                    .iter()
                    .map(|(id, _)| Anchor::page(id.clone()))
                    .collect(),
                AnchorKind::Cluster => self
                    .clusters
                    .iter()
                    .map(|(id, _)| Anchor::cluster(id.clone()))
                    .collect(),
                AnchorKind::Component => Vec::new(),
            }
        }

        fn with_anchor(
            &mut self,
            anchor: &Anchor,
            f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
        ) -> Result<bool, PassError> {
            match anchor {
                Anchor::Module => {
                    f(self)?;
                    Ok(true)
                }
                Anchor::Page(id) => match self.pages.iter().position(|(page, _)| page == id) {
                    Some(index) => {
                        let saved = std::mem::take(&mut self.touched);
                        f(self)?;
                        let child = std::mem::take(&mut self.touched);
                        self.pages[index].1 = child;
                        self.touched = saved;
                        Ok(true)
                    }
                    None => Ok(false),
                },
                Anchor::Cluster(id) => {
                    match self.clusters.iter().position(|(cluster, _)| cluster == id) {
                        Some(index) => {
                            let saved = std::mem::take(&mut self.touched);
                            f(self)?;
                            let child = std::mem::take(&mut self.touched);
                            self.clusters[index].1 = child;
                            self.touched = saved;
                            Ok(true)
                        }
                        None => Ok(false),
                    }
                }
                Anchor::Component(_) => Ok(false),
            }
        }
    }

    struct Touch;

    impl AtomicPass<Tree> for Touch {
        fn name(&self) -> &str {
            "touch"
        }

        fn run(&mut self, scope: &mut Tree, ctx: &mut PassContext<'_>) -> Result<(), PassError> {
            let label = match ctx.anchor {
                Anchor::Module => "module".to_string(),
                Anchor::Page(id) => format!("page:{id}"),
                Anchor::Cluster(id) => format!("cluster:{id}"),
                other => format!("{other:?}"),
            };
            scope.touched.push(label);
            Ok(())
        }
    }

    let mut manager = PassManager::<Tree>::new();
    manager.register(Touch);
    let mut tree = Tree {
        touched: Vec::new(),
        pages: vec![
            ("p1".to_string(), Vec::new()),
            ("p2".to_string(), Vec::new()),
        ],
        clusters: vec![
            ("c1".to_string(), Vec::new()),
            ("c2".to_string(), Vec::new()),
        ],
    };
    manager.run(&mut tree, &schedule).unwrap();

    assert_eq!(tree.touched, ["module"]);
    assert_eq!(tree.pages[0].1, ["page:p1"]);
    assert_eq!(tree.pages[1].1, ["page:p2"]);
    assert_eq!(tree.clusters[0].1, ["cluster:c1"]);
    assert_eq!(tree.clusters[1].1, ["cluster:c2"]);
    assert_eq!(manager.change_log().pass_count(), 5);
}

#[test]
fn decode_boundary_catches_an_invalid_container() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    let invalid = Module::new(vec![
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_result(0, Type::new("diagram.node")),
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("b"))
            .with_result(0, Type::new("diagram.node")),
    ]);
    fs::write(&input, container_bytes(&invalid)).unwrap();

    let result = run(&[
        "--run-pass",
        "noop",
        "-o",
        path_str(&dir.file("out.dirc")),
        path_str(&input),
    ]);
    assert!(!result.status.success());
    let message = stderr(&result);
    assert!(message.contains("invalid chunk container"), "{message}");
    assert!(message.contains("duplicate SSA value"), "{message}");
}

#[test]
fn verify_each_catches_an_invalid_module_after_a_pass() {
    struct BreakPass;

    impl AtomicPass<Module> for BreakPass {
        fn name(&self) -> &str {
            "break"
        }

        fn run(
            &mut self,
            module: &mut Module,
            _ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            module.ops.push(
                Operation::new("diagram.node")
                    .with_attr("id", Attr::str("b"))
                    .with_result(0, Type::new("diagram.node")),
            );
            Ok(())
        }
    }

    let mut module = sample_module();
    let mut manager = PassManager::<Module>::new();
    manager.register(BreakPass);
    manager.set_module_verifier();
    manager.declare_trust_boundary("break");
    let error = manager
        .run(&mut module, &Schedule::new().with_pass(Pass::new("break")))
        .expect_err("verify-each rejects invalid output");
    let message = error.to_string();
    assert!(
        message.contains("verification failed after pass 'break'"),
        "{message}"
    );
    assert!(message.contains("duplicate SSA value"), "{message}");
}

#[test]
fn print_ir_after_all_emits_canonical_text() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    fs::write(&input, container_bytes(&sample_module())).unwrap();

    let result = run(&[
        "--pass-pipeline",
        "noop, count",
        "--print-ir-after-all",
        "-o",
        path_str(&dir.file("out.dirc")),
        path_str(&input),
    ]);
    assert_success(&result);
    let message = stderr(&result);
    assert!(message.contains("// drawing-ir 0.1"), "{message}");
    assert!(message.contains("// after pass 'noop'"), "{message}");
    assert!(message.contains("// after pass 'count'"), "{message}");
    assert_eq!(message.matches("// drawing-ir 0.1").count(), 2);
}

#[test]
fn dump_timing_writes_deterministic_lines_to_stderr() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    fs::write(&input, container_bytes(&sample_module())).unwrap();

    let result = run(&[
        "--run-pass",
        "noop",
        "--dump-timing",
        "-o",
        path_str(&dir.file("out.dirc")),
        path_str(&input),
    ]);
    assert_success(&result);
    let message = stderr(&result);
    assert!(message.contains("timing: total_us="), "{message}");
    assert!(
        message.contains("timing: pass=noop anchor=module elapsed_us="),
        "{message}"
    );
}

#[test]
fn text_input_and_text_output_roundtrip() {
    let dir = TempDir::new();
    let input = dir.file("in.txt");
    let output = dir.file("out.txt");
    let module = parse_generic(&print_generic(&sample_module())).unwrap();
    fs::write(&input, print_generic(&module)).unwrap();

    let result = run(&[
        "--text",
        "--emit-text",
        "--pass-pipeline",
        "noop",
        "-o",
        path_str(&output),
        path_str(&input),
    ]);
    assert_success(&result);
    let text = fs::read_to_string(&output).unwrap();
    let roundtripped = parse_generic(&text).unwrap();
    assert_eq!(semantic_hash(&roundtripped), semantic_hash(&module));
}

#[test]
fn layout_level_phase_runs_via_run_pass() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    let output = dir.file("out.dirc");
    let module = sample_module();
    fs::write(&input, container_bytes(&module)).unwrap();

    let result = run(&[
        "--run-pass",
        "rank",
        "--dump-timing",
        "-o",
        path_str(&output),
        path_str(&input),
    ]);
    assert_success(&result);
    assert!(stderr(&result).contains("timing: pass=rank anchor=layout"));
    assert_eq!(decode_container(&fs::read(&output).unwrap()), module);
}

#[test]
fn invalid_container_fails_closed() {
    let dir = TempDir::new();
    let input = dir.file("in.dirc");
    fs::write(&input, b"definitely not a drawing-ir container").unwrap();

    let result = run(&[
        "--run-pass",
        "noop",
        "-o",
        path_str(&dir.file("out.dirc")),
        path_str(&input),
    ]);
    assert!(!result.status.success());
    assert!(stderr(&result).contains("invalid chunk container"));
}
