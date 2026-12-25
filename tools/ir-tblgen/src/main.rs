//! drawing-ir-tblgen: LLVM TableGen -> Rust schema generator for drawing-ir.
//!
//! Invokes llvm-tblgen --dump-json on the TableGen entry file (defs/ir.td) and
//! commits a deterministic src/schema_gen.rs.  Normal builds need no LLVM;
//! --check verifies the committed file is in sync.

use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCHEMA_VERSION: u32 = 1;
const DEFAULT_TD: &str = "../../crates/drawing-ir/defs/ir.td";
const DEFAULT_OUT: &str = "../../crates/drawing-ir/src/schema_gen.rs";

fn main() {
    if let Err(err) = run() {
        eprintln!("drawing-ir-tblgen: {err}");
        std::process::exit(1);
    }
}

struct Options {
    td: PathBuf,
    include: Option<PathBuf>,
    out: PathBuf,
    tblgen: String,
    check: bool,
    stdout: bool,
}

fn run() -> Result<(), String> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut opts = Options {
        td: manifest.join(DEFAULT_TD),
        include: None,
        out: manifest.join(DEFAULT_OUT),
        tblgen: env::var("LLVM_TBLGEN").unwrap_or_else(|_| "llvm-tblgen".to_string()),
        check: false,
        stdout: false,
    };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--td" => opts.td = PathBuf::from(next(&mut args, "--td")?),
            "--include" => opts.include = Some(PathBuf::from(next(&mut args, "--include")?)),
            "--out" => opts.out = PathBuf::from(next(&mut args, "--out")?),
            "--tblgen" => opts.tblgen = next(&mut args, "--tblgen")?,
            "--check" => opts.check = true,
            "--stdout" => opts.stdout = true,
            "--help" | "-h" => {
                println!(
                    "drawing-ir-tblgen [--td FILE] [--include DIR] [--out FILE] [--tblgen BIN] [--check|--stdout]"
                );
                return Ok(());
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    let include = opts
        .include
        .clone()
        .unwrap_or_else(|| opts.td.parent().unwrap_or(Path::new(".")).to_path_buf());
    let json = run_tblgen(&opts.tblgen, &include, &opts.td)?;
    let schema = parse_schema(&json)?;
    let rendered = render(&schema);
    if opts.stdout {
        print!("{rendered}");
        return Ok(());
    }
    if opts.check {
        let current = fs::read_to_string(&opts.out)
            .map_err(|e| format!("cannot read {}: {e}", opts.out.display()))?;
        if current != rendered {
            return Err(format!(
                "{} is stale; run: cargo run -p drawing-ir-tblgen -- --td {} --out {}",
                opts.out.display(),
                opts.td.display(),
                opts.out.display()
            ));
        }
        println!(
            "drawing-ir-tblgen: {} up to date ({} ops, {} types, {} attrs)",
            opts.out.display(),
            schema.ops.len(),
            schema.types.len(),
            schema.attrs.len()
        );
        return Ok(());
    }
    if let Some(parent) = opts.out.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(&opts.out, rendered)
        .map_err(|e| format!("cannot write {}: {e}", opts.out.display()))?;
    println!(
        "drawing-ir-tblgen: wrote {} ({} ops, {} types, {} attrs, hash 0x{:08x})",
        opts.out.display(),
        schema.ops.len(),
        schema.types.len(),
        schema.attrs.len(),
        schema.source_hash
    );
    Ok(())
}

fn next(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{flag} requires a value"))
}

fn run_tblgen(bin: &str, include: &Path, td: &Path) -> Result<String, String> {
    let output = Command::new(bin)
        .arg("-I")
        .arg(include)
        .arg("-dump-json")
        .arg(td)
        .output()
        .map_err(|e| format!("failed to run {bin}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{bin} failed for {}:\n{}",
            td.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("non-UTF-8 TableGen JSON: {e}"))
}

fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

#[derive(Clone)]
struct Port {
    name: String,
    types: Vec<String>,
    optional: bool,
    variadic: bool,
}

#[derive(Clone)]
struct AttrPort {
    name: String,
    optional: bool,
    default: Option<String>,
    kind: String,
}

#[derive(Clone)]
struct Region {
    name: String,
    kind: String,
}

struct Op {
    name: String,
    dialect: String,
    mnemonic: String,
    traits: Vec<String>,
    interfaces: Vec<String>,
    operands: Vec<Port>,
    results: Vec<Port>,
    attrs: Vec<AttrPort>,
    regions: Vec<Region>,
    successors: Vec<Region>,
    assembly_format: String,
    portability: String,
    has_verifier: bool,
}

/// Declared structure of a named attr: enum values and/or key schema.
#[derive(Clone)]
struct AttrType {
    name: String,
    summary: String,
    values: Vec<String>,
    open: bool,
    /// Some("enum") for EnumAttr, Some("struct") for StructAttr, None for
    /// plain Attr (opaque).  Recorded separately from the value/key lists so
    /// an EnumAttr or StructAttr with no entries stays strict.
    shape: Option<&'static str>,
    keys: Vec<(String, String, bool)>,
}

struct Opt {
    name: String,
    kind: String,
    default: String,
}

#[derive(Clone, Debug)]
enum ScheduleEntry {
    Pass {
        name: String,
        options: Vec<(String, String)>,
    },
    Nested {
        anchor: String,
        entries: Vec<ScheduleEntry>,
    },
}

struct Algorithm {
    name: String,
    family: String,
    aliases: Vec<String>,
    summary: String,
    provider: String,
    open: bool,
    continuity: bool,
    options: Vec<Opt>,
    requires: Vec<String>,
    provides: Vec<String>,
    schedule: Vec<ScheduleEntry>,
}

struct StorageRecord {
    name: String,
    chunk_kind: String,
    columns: Vec<(String, String)>,
}

struct Schema {
    ops: Vec<Op>,
    interfaces: Vec<(String, String)>,
    types: Vec<(String, String)>,
    attrs: Vec<AttrType>,
    algorithms: Vec<Algorithm>,
    dialects: Vec<String>,
    records: Vec<StorageRecord>,
    source_hash: u32,
}

const ALGORITHM_FAMILIES: &[&str] = &[
    "layered",
    "stress",
    "force",
    "multiscale",
    "radial",
    "circular",
    "tree",
    "treemap",
    "packing",
    "routing",
    "grid",
    "sequence",
    "ports",
    "near",
];

const OPTION_KINDS: &[&str] = &["str", "i64", "f64", "bool", "bytes", "list", "dict", "any"];

fn dag_operand_strings(dag: &Value, what: &str) -> Result<Vec<Option<String>>, String> {
    let args = dag
        .get("args")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{what}: dag has no args"))?;
    let mut fields = Vec::new();
    for pair in args {
        let v = pair
            .as_array()
            .and_then(|p| p.first())
            .ok_or_else(|| format!("{what}: dag arg is not a pair"))?;
        fields.push(match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            Value::Object(o) => o
                .get("value")
                .or_else(|| o.get("printable"))
                .and_then(Value::as_str)
                .map(str::to_string),
            _ => None,
        });
    }
    Ok(fields)
}

/// Names (`attrName`) of all non-anonymous EnumAttr definitions.  Algorithms
/// may use these as option kinds alongside the primitive kinds, so option
/// values are validated against the enum's declared vocabulary/openedness.
fn enum_attr_names(root: &Map<String, Value>) -> Result<BTreeSet<String>, String> {
    let list = root
        .get("!instanceof")
        .and_then(Value::as_object)
        .and_then(|m| m.get("Attr"))
        .and_then(Value::as_array)
        .ok_or_else(|| "missing !instanceof.Attr".to_string())?;
    let mut out = BTreeSet::new();
    for name in list {
        let rec_name = name
            .as_str()
            .ok_or_else(|| "!instanceof.Attr contains non-string".to_string())?;
        let rec = record(root, rec_name)?;
        if rec
            .get("!anonymous")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let has_enum = rec.contains_key("enumValues");
        if has_enum && let Some(an) = rec.get("attrName").and_then(Value::as_str) {
            out.insert(an.to_string());
        }
    }
    Ok(out)
}

fn schedule_arg_string(pair: &Value) -> Option<String> {
    pair.as_array()
        .and_then(|p| p.first())
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn parse_schedule_entry(dag: &Value, algorithm: &str) -> Result<ScheduleEntry, String> {
    let kind = dag.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind != "dag" {
        return Err(format!(
            "algorithm {algorithm}: layout schedule entry is not a dag"
        ));
    }
    let operator = dag
        .get("operator")
        .and_then(|op| op.get("def"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("algorithm {algorithm}: layout schedule entry has no operator"))?;
    let args = dag
        .get("args")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("algorithm {algorithm}: layout schedule entry has no args"))?;
    let first = args
        .first()
        .and_then(schedule_arg_string)
        .ok_or_else(|| format!("algorithm {algorithm}: schedule entry needs a string head"))?;
    match operator {
        "schedPass" => {
            let mut options = Vec::new();
            for arg in &args[1..] {
                let opt_dag = arg.as_array().and_then(|p| p.first());
                let Some(opt_dag) = opt_dag else {
                    return Err(format!(
                        "algorithm {algorithm}: pass '{first}' option is not a dag"
                    ));
                };
                let op = opt_dag
                    .get("operator")
                    .and_then(|op| op.get("def"))
                    .and_then(Value::as_str);
                if op != Some("schedOpt") {
                    return Err(format!(
                        "algorithm {algorithm}: pass '{first}' expects (schedOpt \"key\", \"value\")"
                    ));
                }
                let oargs = opt_dag
                    .get("args")
                    .and_then(Value::as_array)
                    .ok_or_else(|| format!("algorithm {algorithm}: malformed schedOpt"))?;
                if oargs.len() != 2 {
                    return Err(format!(
                        "algorithm {algorithm}: schedOpt needs key and value"
                    ));
                }
                let key = schedule_arg_string(&oargs[0]).ok_or_else(|| {
                    format!("algorithm {algorithm}: schedOpt key must be a string")
                })?;
                let value = schedule_arg_string(&oargs[1]).ok_or_else(|| {
                    format!("algorithm {algorithm}: schedOpt value must be a string")
                })?;
                if options.iter().any(|(k, _): &(String, String)| k == &key) {
                    return Err(format!(
                        "algorithm {algorithm}: pass '{first}' duplicate option '{key}'"
                    ));
                }
                options.push((key, value));
            }
            Ok(ScheduleEntry::Pass {
                name: first,
                options,
            })
        }
        "schedNested" => {
            if !matches!(first.as_str(), "module" | "page" | "cluster" | "component") {
                return Err(format!(
                    "algorithm {algorithm}: schedule anchor '{first}' is not module/page/cluster/component"
                ));
            }
            if args.len() < 2 {
                return Err(format!(
                    "algorithm {algorithm}: nested schedule '{first}' has no entries"
                ));
            }
            let mut entries = Vec::new();
            for arg in &args[1..] {
                let child = arg.as_array().and_then(|p| p.first()).ok_or_else(|| {
                    format!("algorithm {algorithm}: nested schedule child is not a dag")
                })?;
                entries.push(parse_schedule_entry(child, algorithm)?);
            }
            Ok(ScheduleEntry::Nested {
                anchor: first,
                entries,
            })
        }
        other => Err(format!(
            "algorithm {algorithm}: unknown layout schedule operator '{other}'"
        )),
    }
}

fn parse_schedule(rec: &Map<String, Value>, algorithm: &str) -> Result<Vec<ScheduleEntry>, String> {
    let Some(value) = rec.get("schedule") else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("algorithm {algorithm}: schedule is not a list"))?;
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(list.len());
    for dag in list {
        out.push(parse_schedule_entry(dag, algorithm)?);
    }
    Ok(out)
}

fn parse_algorithms(
    root: &Map<String, Value>,
    enum_kinds: &BTreeSet<String>,
) -> Result<Vec<Algorithm>, String> {
    let names = |class: &str| -> Result<Vec<String>, String> {
        let list = root
            .get("!instanceof")
            .and_then(Value::as_object)
            .and_then(|m| m.get(class))
            .and_then(Value::as_array)
            .ok_or_else(|| format!("missing !instanceof.{class}"))?;
        list.iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("!instanceof.{class} contains non-string"))
            })
            .collect()
    };
    let mut out: Vec<Algorithm> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new(); // (name-or-alias, owner)
    for rec_name in names("Algorithm")? {
        let rec = record(root, &rec_name)?;
        let name = string_field(rec, "algName")?;
        let family = string_field(rec, "algFamily")?;
        if !ALGORITHM_FAMILIES.contains(&family.as_str()) {
            return Err(format!(
                "algorithm {name}: family '{family}' is not one of {}",
                ALGORITHM_FAMILIES.join(", ")
            ));
        }
        let str_list = |field: &str| -> Result<Vec<String>, String> {
            match rec.get(field) {
                Some(Value::Array(a)) => a
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_string)
                            .ok_or_else(|| format!("algorithm {name}: {field} contains non-string"))
                    })
                    .collect(),
                None => Ok(Vec::new()),
                _ => Err(format!("algorithm {name}: {field} is not a list")),
            }
        };
        let aliases = str_list("aliasNames")?;
        let requires = str_list("requiresCaps")?;
        let provides = str_list("providesCaps")?;
        let mut options = Vec::new();
        if let Some(list) = rec.get("optionSchema").and_then(Value::as_array) {
            for dag in list {
                let fields = dag_operand_strings(dag, &format!("algorithm {name}: optionSchema"))?;
                if fields.len() != 3 {
                    return Err(format!(
                        "algorithm {name}: options are (opt \"name\", kind, default), got {fields:?}"
                    ));
                }
                let oname = fields[0]
                    .clone()
                    .ok_or_else(|| format!("algorithm {name}: option has no name"))?;
                let kind = fields[1]
                    .clone()
                    .ok_or_else(|| format!("algorithm {name}: option '{oname}' has no kind"))?;
                let default = fields[2].clone().unwrap_or_default();
                if !OPTION_KINDS.contains(&kind.as_str()) && !enum_kinds.contains(&kind) {
                    return Err(format!(
                        "algorithm {name}: option '{oname}' kind '{kind}' is not one of {} or a declared EnumAttr",
                        OPTION_KINDS.join(", ")
                    ));
                }
                if options.iter().any(|o: &Opt| o.name == oname) {
                    return Err(format!("algorithm {name}: duplicate option '{oname}'"));
                }
                options.push(Opt {
                    name: oname,
                    kind,
                    default,
                });
            }
        }
        for key in std::iter::once(&name).chain(aliases.iter()) {
            if let Some((_, owner)) = seen.iter().find(|(k, _)| k == key) {
                return Err(format!(
                    "algorithm {name}: name or alias '{key}' already used by algorithm {owner}"
                ));
            }
            seen.push((key.clone(), name.clone()));
        }
        let schedule = parse_schedule(rec, &name)?;
        out.push(Algorithm {
            name,
            family,
            aliases,
            summary: rec
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            provider: rec
                .get("providerFeature")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            open: match rec.get("openWorld") {
                Some(Value::Bool(b)) => *b,
                Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
                _ => false,
            },
            continuity: match rec.get("supportsContinuity") {
                Some(Value::Bool(b)) => *b,
                Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
                _ => false,
            },
            options,
            requires,
            provides,
            schedule,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn parse_schema(json: &str) -> Result<Schema, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let root = root
        .as_object()
        .ok_or_else(|| "TableGen JSON root is not an object".to_string())?;
    let inst = root
        .get("!instanceof")
        .and_then(Value::as_object)
        .ok_or_else(|| "missing !instanceof".to_string())?;
    let names = |class: &str| -> Result<Vec<String>, String> {
        let list = inst
            .get(class)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("missing !instanceof.{class}"))?;
        list.iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("!instanceof.{class} contains non-string"))
            })
            .collect()
    };
    let mut dialects = Vec::new();
    for name in names("Dialect")? {
        let rec = record(root, &name)?;
        let d = string_field(rec, "dialectName")?;
        if !dialects.contains(&d) {
            dialects.push(d);
        }
    }
    dialects.sort();
    let mut types = Vec::new();
    for name in names("Type")? {
        let rec = record(root, &name)?;
        if rec
            .get("!anonymous")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(tn) = rec.get("typeName").and_then(Value::as_str) else {
            continue;
        };
        if matches!(tn, "variadic" | "optional" | "anyof") {
            continue;
        }
        let summary = rec
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        types.push((tn.to_string(), summary));
    }
    types.sort();
    let mut interfaces = Vec::new();
    for name in names("OpInterface")? {
        let rec = record(root, &name)?;
        let iname = string_field(rec, "interfaceName")?;
        let summary = rec
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if interfaces.iter().any(|(n, _)| n == &iname) {
            return Err(format!("duplicate OpInterface '{iname}'"));
        }
        interfaces.push((iname, summary));
    }
    interfaces.sort();
    let enum_kinds = enum_attr_names(root)?;
    let algorithms = parse_algorithms(root, &enum_kinds)?;
    let mut attrs = Vec::new();
    for name in names("Attr")? {
        let rec = record(root, &name)?;
        if rec
            .get("!anonymous")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(an) = rec.get("attrName").and_then(Value::as_str) else {
            continue;
        };
        if matches!(an, "list" | "optional" | "default") {
            continue;
        }
        let summary = rec
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let values = match rec.get("enumValues").and_then(Value::as_array) {
            Some(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            None => Vec::new(),
        };
        let flag = |field: &str| match rec.get(field) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
            Some(Value::String(s)) => s == "1" || s == "true",
            _ => false,
        };
        let mut keys = Vec::new();
        if let Some(list) = rec.get("keySchema").and_then(Value::as_array) {
            for dag in list {
                let args = dag
                    .get("args")
                    .and_then(Value::as_array)
                    .ok_or_else(|| format!("{an}: keySchema entry is not a dag"))?;
                // dump-json renders `(key "a", "str", 1)` as pairs
                // [[value, null], ...]; the value is the first element.
                let mut fields: Vec<Option<String>> = Vec::new();
                for pair in args {
                    let v = pair
                        .as_array()
                        .and_then(|p| p.first())
                        .ok_or_else(|| format!("{an}: keySchema arg is not a pair"))?;
                    let text = match v {
                        Value::String(s) => Some(s.clone()),
                        Value::Number(n) => Some(n.to_string()),
                        Value::Bool(b) => Some(b.to_string()),
                        Value::Object(o) => o
                            .get("value")
                            .or_else(|| o.get("printable"))
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        _ => None,
                    };
                    fields.push(text);
                }
                if fields.len() != 3 {
                    return Err(format!(
                        "{an}: keySchema entries are (key \"name\", kind, required), got {fields:?}"
                    ));
                }
                let name = fields[0]
                    .clone()
                    .ok_or_else(|| format!("{an}: keySchema key has no name"))?;
                let kind = fields[1]
                    .clone()
                    .ok_or_else(|| format!("{an}: key '{name}' has no kind"))?;
                let required = matches!(fields[2].as_deref(), Some("1") | Some("true"));
                keys.push((name, kind, required));
            }
        }
        let alg_ref = match rec.get("algorithmRef") {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
            _ => false,
        };
        let (shape, values) = if alg_ref {
            // AlgorithmRefAttr: values are all registered algorithm names.
            let all = algorithms.iter().map(|a| a.name.clone()).collect();
            (Some("Enum"), all)
        } else if rec.contains_key("enumValues") {
            (Some("Enum"), values)
        } else if rec.contains_key("keySchema") {
            (Some("Struct"), values)
        } else {
            (None, values)
        };
        attrs.push(AttrType {
            name: an.to_string(),
            summary,
            values,
            open: flag("openWorld"),
            shape,
            keys,
        });
    }
    attrs.sort_by(|a, b| a.name.cmp(&b.name));
    let mut ops = Vec::new();
    for rec_name in names("Op")? {
        let rec = record(root, &rec_name)?;
        ops.push(parse_op(root, &rec_name, rec)?);
    }
    ops.sort_by(|a, b| a.name.cmp(&b.name));
    let mut records = Vec::new();
    for rec_name in names("StorageRecord")? {
        let rec = record(root, &rec_name)?;
        let Some(name) = rec.get("recordName").and_then(Value::as_str) else {
            continue;
        };
        let chunk_kind = rec
            .get("chunkKind")
            .and_then(Value::as_str)
            .unwrap_or("Element")
            .to_string();
        let mut columns = Vec::new();
        if let Some(list) = rec.get("columnSchema").and_then(Value::as_array) {
            for dag in list {
                let fields = dag_operand_strings(dag, &format!("record {name}: columnSchema"))?;
                if fields.len() != 2 {
                    return Err(format!(
                        "record {name}: columns are (col \"name\", kind), got {fields:?}"
                    ));
                }
                let col_name = fields[0]
                    .clone()
                    .ok_or_else(|| format!("record {name}: column has no name"))?;
                let col_kind = fields[1]
                    .clone()
                    .ok_or_else(|| format!("record {name}: column '{col_name}' has no kind"))?;
                columns.push((col_name, col_kind));
            }
        }
        records.push(StorageRecord {
            name: name.to_string(),
            chunk_kind,
            columns,
        });
    }
    records.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Schema {
        ops,
        interfaces,
        types,
        attrs,
        algorithms,
        dialects,
        records,
        source_hash: fnv1a(json.as_bytes()),
    })
}

fn parse_op(
    root: &Map<String, Value>,
    rec_name: &str,
    rec: &Map<String, Value>,
) -> Result<Op, String> {
    let dialect_record = rec
        .get("dialect")
        .and_then(def_name)
        .ok_or_else(|| format!("op {rec_name}: missing dialect"))?;
    let dialect = string_field(record(root, &dialect_record)?, "dialectName")?;
    let mnemonic = string_field(rec, "opName")?;
    let name = format!("{dialect}.{mnemonic}");
    let mut operands = Vec::new();
    let mut attrs = Vec::new();
    for (arg_name, def) in dag_args(rec, "arguments")? {
        let rec_arg = record(root, &def)?;
        if superclasses(rec_arg).contains(&"Attr") {
            attrs.push(parse_attr_port(root, &arg_name, &def)?);
        } else if superclasses(rec_arg).contains(&"Type") {
            operands.push(parse_port(root, &arg_name, &def)?);
        } else {
            return Err(format!(
                "op {name}: argument {arg_name} ({def}) is neither Type nor Attr"
            ));
        }
    }
    let mut results = Vec::new();
    for (arg_name, def) in dag_args(rec, "results")? {
        results.push(parse_port(root, &arg_name, &def)?);
    }
    attrs.sort_by(|a, b| a.name.cmp(&b.name));
    let regions = dag_args(rec, "regions")?
        .into_iter()
        .map(|(name, kind)| Region { name, kind })
        .collect();
    let successors = dag_args(rec, "successors")?
        .into_iter()
        .map(|(name, kind)| Region { name, kind })
        .collect();
    let mut traits = Vec::new();
    if let Some(list) = rec.get("opTraits").and_then(Value::as_array) {
        for value in list {
            let Some(def) = def_name(value) else {
                continue;
            };
            let tr = record(root, &def)?;
            traits.push(
                tr.get("traitName")
                    .and_then(Value::as_str)
                    .unwrap_or(def.as_str())
                    .to_string(),
            );
        }
    }
    let mut interfaces = Vec::new();
    if let Some(list) = rec.get("opInterfaces").and_then(Value::as_array) {
        for value in list {
            let Some(def) = def_name(value) else {
                continue;
            };
            let ir = record(root, &def)?;
            let iname = ir
                .get("interfaceName")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("op {name}: '{def}' is not an OpInterface"))?;
            if !interfaces.iter().any(|i| i == iname) {
                interfaces.push(iname.to_string());
            }
        }
    }
    interfaces.sort();
    Ok(Op {
        name,
        dialect,
        mnemonic,
        traits,
        interfaces,
        operands,
        results,
        attrs,
        regions,
        successors,
        assembly_format: rec
            .get("assemblyFormat")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        portability: rec
            .get("portability")
            .and_then(Value::as_str)
            .unwrap_or("portable")
            .to_string(),
        has_verifier: rec.get("hasVerifier").and_then(Value::as_i64).unwrap_or(0) != 0,
    })
}

fn parse_port(root: &Map<String, Value>, name: &str, def: &str) -> Result<Port, String> {
    let (types, optional, variadic) = constraint_types(root, def)?;
    Ok(Port {
        name: name.to_string(),
        types,
        optional,
        variadic,
    })
}

fn constraint_types(
    root: &Map<String, Value>,
    def: &str,
) -> Result<(Vec<String>, bool, bool), String> {
    let rec = record(root, def)?;
    let sup = superclasses(rec);
    if sup.contains(&"Variadic") {
        let elem = rec
            .get("elem")
            .and_then(def_name)
            .ok_or_else(|| format!("{def}: no elem"))?;
        let (types, optional, _) = constraint_types(root, &elem)?;
        return Ok((types, optional, true));
    }
    if sup.contains(&"Optional") {
        let elem = rec
            .get("elem")
            .and_then(def_name)
            .ok_or_else(|| format!("{def}: no elem"))?;
        let (types, _, variadic) = constraint_types(root, &elem)?;
        return Ok((types, true, variadic));
    }
    if sup.contains(&"AnyOf") {
        let alts = rec
            .get("alts")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{def}: no alts"))?;
        let mut out = Vec::new();
        let mut optional = false;
        let mut variadic = false;
        for alt in alts {
            let alt = def_name(alt).ok_or_else(|| format!("{def}: bad alt"))?;
            let (types, o, v) = constraint_types(root, &alt)?;
            for t in types {
                if !out.contains(&t) {
                    out.push(t);
                }
            }
            optional |= o;
            variadic |= v;
        }
        return Ok((out, optional, variadic));
    }
    let type_name = rec
        .get("typeName")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{def}: not a Type constraint"))?;
    Ok((vec![type_name.to_string()], false, false))
}

fn parse_attr_port(root: &Map<String, Value>, name: &str, def: &str) -> Result<AttrPort, String> {
    let rec = record(root, def)?;
    let sup = superclasses(rec);
    if sup.contains(&"DefaultValuedAttr") {
        let elem = rec
            .get("elem")
            .and_then(def_name)
            .ok_or_else(|| format!("{def}: no elem"))?;
        let elem_rec = record(root, &elem)?;
        let inner = elem_rec
            .get("attrName")
            .and_then(Value::as_str)
            .unwrap_or("attr");
        return Ok(AttrPort {
            name: name.to_string(),
            optional: true,
            default: Some(string_field(rec, "defaultValue")?),
            kind: inner.to_string(),
        });
    }
    if sup.contains(&"OptionalAttr") {
        let elem = rec
            .get("elem")
            .and_then(def_name)
            .ok_or_else(|| format!("{def}: no elem"))?;
        let elem_rec = record(root, &elem)?;
        let inner = elem_rec
            .get("attrName")
            .and_then(Value::as_str)
            .unwrap_or("attr");
        return Ok(AttrPort {
            name: name.to_string(),
            optional: true,
            default: None,
            kind: inner.to_string(),
        });
    }
    if sup.contains(&"ListAttr") {
        let elem = rec
            .get("elem")
            .and_then(def_name)
            .ok_or_else(|| format!("{def}: no elem"))?;
        let elem_rec = record(root, &elem)?;
        let inner = elem_rec
            .get("attrName")
            .and_then(Value::as_str)
            .unwrap_or("attr");
        return Ok(AttrPort {
            name: name.to_string(),
            optional: false,
            default: None,
            kind: format!("list<{inner}>"),
        });
    }
    let kind = rec
        .get("attrName")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{def}: not an Attr constraint"))?
        .to_string();
    Ok(AttrPort {
        name: name.to_string(),
        optional: false,
        default: None,
        kind,
    })
}

fn record<'a>(root: &'a Map<String, Value>, name: &str) -> Result<&'a Map<String, Value>, String> {
    root.get(name)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("missing record '{name}'"))
}

fn string_field(rec: &Map<String, Value>, field: &str) -> Result<String, String> {
    rec.get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("record missing string field '{field}'"))
}

fn superclasses(rec: &Map<String, Value>) -> Vec<&str> {
    rec.get("!superclasses")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn def_name(value: &Value) -> Option<String> {
    match value {
        Value::Object(obj) => obj.get("def").and_then(Value::as_str).map(str::to_string),
        Value::String(s) if !s.is_empty() && !s.contains(' ') => Some(s.clone()),
        _ => None,
    }
}

fn dag_args(rec: &Map<String, Value>, field: &str) -> Result<Vec<(String, String)>, String> {
    let Some(dag) = rec.get(field) else {
        return Ok(Vec::new());
    };
    let Some(args) = dag.get("args").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for pair in args {
        let pair = pair
            .as_array()
            .ok_or_else(|| format!("{field}: dag arg not pair"))?;
        if pair.len() != 2 {
            continue;
        }
        let def = def_name(&pair[0]).ok_or_else(|| format!("{field}: dag arg has no def"))?;
        let name = match &pair[1] {
            Value::String(s) => s.clone(),
            Value::Object(obj) => obj
                .get("value")
                .and_then(Value::as_str)
                .or_else(|| obj.get("printable").and_then(Value::as_str))
                .unwrap_or("arg")
                .to_string(),
            _ => "arg".to_string(),
        };
        let name = name.trim_start_matches('$').to_string();
        out.push((name, def));
    }
    Ok(out)
}

fn rstr(s: &str) -> String {
    format!("{:?}", s)
}

fn ident(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
        } else {
            out.push('_');
        }
    }
    out
}

fn emit_schedule_entries(out: &mut String, id: &mut usize, entries: &[ScheduleEntry]) -> String {
    let mut lines = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            ScheduleEntry::Pass { name, options } => {
                let opts = if options.is_empty() {
                    "&[]".to_string()
                } else {
                    format!(
                        "&[{}]",
                        options
                            .iter()
                            .map(|(k, v)| format!("({}, {})", rstr(k), rstr(v)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                lines.push(format!(
                    "AlgorithmScheduleEntry::Pass {{ name: {}, options: {} }}",
                    rstr(name),
                    opts
                ));
            }
            ScheduleEntry::Nested { anchor, entries } => {
                let child = emit_schedule_entries(out, id, entries);
                lines.push(format!(
                    "AlgorithmScheduleEntry::Nested {{ anchor: {}, entries: {} }}",
                    rstr(anchor),
                    child
                ));
            }
        }
    }
    let name = format!("ALG_SCHEDULE_{}", *id);
    *id += 1;
    let _ = writeln!(
        out,
        "\n#[rustfmt::skip]\nstatic {name}: &[AlgorithmScheduleEntry] = &["
    );
    for line in lines {
        let _ = writeln!(out, "    {line},");
    }
    let _ = writeln!(out, "];");
    name
}

fn render(schema: &Schema) -> String {
    let mut out = String::new();
    out.push_str(
        "// @generated by drawing-ir-tblgen from crates/drawing-ir/defs/ir.td
",
    );
    let _ = writeln!(out, "// SCHEMA_VERSION: {}", SCHEMA_VERSION);
    let _ = writeln!(out, "// source_hash: 0x{:08x}", schema.source_hash);
    out.push_str("// Do not edit by hand; run drawing-ir-tblgen to regenerate.\n\n");
    out.push_str("#[rustfmt::skip]\n");
    let _ = writeln!(out, "pub const SCHEMA_VERSION: u32 = {SCHEMA_VERSION};");
    let _ = writeln!(
        out,
        "pub const SOURCE_HASH: u32 = 0x{:08x};",
        schema.source_hash
    );
    out.push_str(
        r#"
#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct PortInfo {
    pub name: &'static str,
    pub types: &'static [&'static str],
    pub optional: bool,
    pub variadic: bool,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct RegionInfo {
    pub name: &'static str,
    pub kind: &'static str,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct OpInfo {
    pub name: &'static str,
    pub dialect: &'static str,
    pub mnemonic: &'static str,
    pub traits: &'static [&'static str],
    pub operands: &'static [PortInfo],
    pub results: &'static [PortInfo],
    pub attrs: &'static [AttrInfo],
    pub required_attrs: &'static [&'static str],
    pub regions: &'static [RegionInfo],
    pub successors: &'static [RegionInfo],
    pub assembly_format: &'static str,
    pub portability: &'static str,
    pub has_verifier: bool,
    pub has_algorithm_options: bool,
    /// Generated per-op attribute lookup (no runtime binary search).
    pub attr_lookup: fn(&str) -> Option<&'static StorageColumnInfo>,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct TypeInfo {
    pub name: &'static str,
    pub summary: &'static str,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Str = 0,
    Bytes = 1,
    Bool = 2,
    I64 = 3,
    F64 = 4,
    List = 5,
    Dict = 6,
    Any = 7,
    ListInner = 8,
    EnumAttr = 9,
    Other = 10,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInfo {
    pub name: &'static str,
    pub kind: &'static str,
    pub required: bool,
    pub kind_code: KeyKind,
    pub enum_index: u16,
}

/// How a named attr's values are shaped.  `Opaque` attrs are plain `Attr`
/// definitions: the verifier only checks the primitive kind, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Opaque,
    Enum,
    Struct,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct OptInfo {
    pub name: &'static str,
    pub kind: &'static str,
    pub default: &'static str,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub enum AlgorithmScheduleEntry {
    Pass {
        name: &'static str,
        options: &'static [(&'static str, &'static str)],
    },
    Nested {
        anchor: &'static str,
        entries: &'static [AlgorithmScheduleEntry],
    },
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct AlgorithmInfo {
    pub name: &'static str,
    pub family: &'static str,
    pub aliases: &'static [&'static str],
    pub summary: &'static str,
    /// graphviz-rs feature implementing this algorithm; "core" for always
    /// compiled engines, "" for registered reference algorithms.
    pub provider: &'static str,
    /// Open algorithms accept undeclared options.
    pub open: bool,
    /// Engine can reuse the previous revision's layout chunk (T-093/T-097).
    pub continuity: bool,
    /// Optional layout-level sub-schedule (T-064); empty = one atomic pass.
    pub schedule: &'static [AlgorithmScheduleEntry],
    pub options: &'static [OptInfo],
    pub requires: &'static [&'static str],
    pub provides: &'static [&'static str],
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct AttrTypeInfo {
    pub name: &'static str,
    pub summary: &'static str,
    /// Declared values for EnumAttr; empty for non-enum attrs.
    pub values: &'static [&'static str],
    /// Open enums accept undeclared values; open structs accept undeclared keys.
    pub open: bool,
    /// Enum / Struct for EnumAttr / StructAttr, Opaque for plain Attr.
    pub shape: Shape,
    /// Declared key schema for StructAttr; empty when undeclared.
    pub keys: &'static [KeyInfo],
    /// Required key names of a StructAttr, sorted; empty when all optional.
    pub required_keys: &'static [&'static str],
    /// Generated key lookup for a StructAttr (no runtime binary search).
    pub key_lookup: fn(&str) -> Option<&'static KeyInfo>,
}

/// Generated storage classification for one operation attribute column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageKind {
    I64,
    F64,
    Bool,
    Str,
    Bytes,
    Unit,
    Type,
    Array,
    Dict,
    Any,
    Complex,
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct StorageColumnInfo {
    pub name: &'static str,
    pub kind: &'static str,
    pub optional: bool,
    pub default: Option<&'static str>,
    pub storage: StorageKind,
    /// Direct pointer to the declared attr schema, if `kind` names one.
    pub attr_type: Option<&'static AttrTypeInfo>,
}

/// Historical name used by the op interface/schema tables; the typed storage
/// column descriptor is a strict superset of the old attribute descriptor.
pub type AttrInfo = StorageColumnInfo;
"#,
    );
    out.push_str("\n#[rustfmt::skip]\npub static DIALECTS: &[&str] = &[\n");
    for d in &schema.dialects {
        let _ = writeln!(out, "    {},", rstr(d));
    }
    out.push_str("];\n\n#[rustfmt::skip]\npub static TYPES: &[TypeInfo] = &[\n");
    for (n, s) in &schema.types {
        let _ = writeln!(
            out,
            "    TypeInfo {{ name: {}, summary: {} }},",
            rstr(n),
            rstr(s)
        );
    }
    out.push_str("];\n\n");
    let attr_index: std::collections::HashMap<&str, usize> = schema
        .attrs
        .iter()
        .enumerate()
        .map(|(index, attr)| (attr.name.as_str(), index))
        .collect();
    let mut keyed: Vec<(String, &AttrType)> =
        schema.attrs.iter().map(|a| (ident(&a.name), a)).collect();
    keyed.retain(|(_, a)| !a.keys.is_empty());
    for (id, a) in &keyed {
        out.push_str("#[rustfmt::skip]\n");
        let _ = writeln!(out, "static ATTR_KEYS_{id}: &[KeyInfo] = &[");
        for (name, kind, required) in &a.keys {
            let kind_code = key_kind_name(kind, &attr_index, schema);
            let enum_index = if kind_code == "EnumAttr" {
                attr_index
                    .get(kind.as_str())
                    .map(|index| index.to_string())
                    .unwrap_or_else(|| "u16::MAX".to_string())
            } else {
                "u16::MAX".to_string()
            };
            let _ = writeln!(
                out,
                "    KeyInfo {{ name: {}, kind: {}, required: {}, kind_code: KeyKind::{}, enum_index: {} }},",
                rstr(name),
                rstr(kind),
                required,
                kind_code,
                enum_index
            );
        }
        out.push_str("];\n");
        out.push_str("#[rustfmt::skip]\n#[allow(non_snake_case)]\n");
        let _ = writeln!(
            out,
            "fn lookup_attr_keys_{id}(key: &str) -> Option<&'static KeyInfo> {{"
        );
        out.push_str("    match key {\n");
        for (index, (name, _, _)) in a.keys.iter().enumerate() {
            let _ = writeln!(
                out,
                "        {} => Some(&ATTR_KEYS_{id}[{index}]),",
                rstr(name)
            );
        }
        out.push_str("        _ => None,\n    }\n}\n");
    }
    out.push_str(
        "#[rustfmt::skip]\nfn lookup_no_attr_keys(_: &str) -> Option<&'static KeyInfo> { None }\n",
    );
    let _ = writeln!(
        out,
        "\n#[rustfmt::skip]\npub static ATTRS: &[AttrTypeInfo] = &["
    );
    for a in &schema.attrs {
        let values = a
            .values
            .iter()
            .map(|v| rstr(v))
            .collect::<Vec<_>>()
            .join(", ");
        let keys = if a.keys.is_empty() {
            "&[]".to_string()
        } else {
            format!("ATTR_KEYS_{}", ident(&a.name))
        };
        let key_lookup = if a.keys.is_empty() {
            "lookup_no_attr_keys".to_string()
        } else {
            format!("lookup_attr_keys_{}", ident(&a.name))
        };
        let required_keys = a
            .keys
            .iter()
            .filter(|(_, _, required)| *required)
            .map(|(name, _, _)| rstr(name))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "    AttrTypeInfo {{ name: {}, summary: {}, values: &[{}], open: {}, shape: Shape::{}, keys: {}, required_keys: &[{}], key_lookup: {} }},",
            rstr(&a.name),
            rstr(&a.summary),
            values,
            a.open,
            a.shape.unwrap_or("Opaque"),
            keys,
            required_keys,
            key_lookup
        );
    }
    out.push_str("];\n\n");
    let slist = |items: &[String]| items.iter().map(|v| rstr(v)).collect::<Vec<_>>().join(", ");
    for a in &schema.algorithms {
        if a.options.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "#[rustfmt::skip]\nstatic ALG_{}_OPTIONS: &[OptInfo] = &[",
            ident(&a.name)
        );
        for o in &a.options {
            let _ = writeln!(
                out,
                "    OptInfo {{ name: {}, kind: {}, default: {} }},",
                rstr(&o.name),
                rstr(&o.kind),
                rstr(&o.default)
            );
        }
        out.push_str("];\n");
    }
    let mut schedule_id = 0usize;
    let mut schedule_refs: Vec<String> = Vec::with_capacity(schema.algorithms.len());
    for a in &schema.algorithms {
        let schedule = if a.schedule.is_empty() {
            "&[]".to_string()
        } else {
            emit_schedule_entries(&mut out, &mut schedule_id, &a.schedule)
        };
        schedule_refs.push(schedule);
    }
    out.push_str("\n#[rustfmt::skip]\npub static ALGORITHMS: &[AlgorithmInfo] = &[\n");
    for (a, schedule) in schema.algorithms.iter().zip(schedule_refs.iter()) {
        let options = if a.options.is_empty() {
            "&[]".to_string()
        } else {
            format!("ALG_{}_OPTIONS", ident(&a.name))
        };
        let _ = writeln!(
            out,
            "    AlgorithmInfo {{ name: {}, family: {}, aliases: &[{}], summary: {}, provider: {}, open: {}, continuity: {}, schedule: {}, options: {}, requires: &[{}], provides: &[{}] }},",
            rstr(&a.name),
            rstr(&a.family),
            slist(&a.aliases),
            rstr(&a.summary),
            rstr(&a.provider),
            a.open,
            a.continuity,
            schedule,
            options,
            slist(&a.requires),
            slist(&a.provides)
        );
    }
    out.push_str("];\n");
    out.push_str("\n#[rustfmt::skip]\npub fn algorithm(name: &str) -> Option<&'static AlgorithmInfo> {\n    ALGORITHMS.iter().find(|a| a.name == name || a.aliases.contains(&name))\n}\n");
    out.push_str("\n#[rustfmt::skip]\npub static ALGORITHM_NAMES: &[&str] = &[");
    let _ = write!(
        out,
        "{}",
        schema
            .algorithms
            .iter()
            .map(|a| rstr(&a.name))
            .collect::<Vec<_>>()
            .join(", ")
    );
    out.push_str("];\n");
    out.push('\n');
    for op in &schema.ops {
        let id = ident(&op.name);
        out.push_str("#[rustfmt::skip]\n");
        let _ = writeln!(out, "static OP_{id}_OPERANDS: &[PortInfo] = &[");
        for p in &op.operands {
            render_port(&mut out, p);
        }
        out.push_str("];\n");
        out.push_str("#[rustfmt::skip]\n");
        let _ = writeln!(out, "static OP_{id}_RESULTS: &[PortInfo] = &[");
        for p in &op.results {
            render_port(&mut out, p);
        }
        out.push_str("];\n");
        out.push_str("#[rustfmt::skip]\n");
        let _ = writeln!(out, "static OP_{id}_ATTRS: &[StorageColumnInfo] = &[");
        for a in &op.attrs {
            let default = a
                .default
                .as_ref()
                .map(|d| format!("Some({})", rstr(d)))
                .unwrap_or_else(|| "None".to_string());
            let attr_type = schema
                .attrs
                .iter()
                .position(|attr| attr.name == a.kind)
                .map(|index| format!("Some(&ATTRS[{index}])"))
                .unwrap_or_else(|| "None".to_string());
            let _ = writeln!(
                out,
                "    StorageColumnInfo {{ name: {}, kind: {}, optional: {}, default: {}, storage: StorageKind::{}, attr_type: {} }},",
                rstr(&a.name),
                rstr(&a.kind),
                a.optional,
                default,
                storage_kind(&a.kind),
                attr_type
            );
        }
        out.push_str("];\n");
        out.push_str("#[rustfmt::skip]\n");
        let _ = writeln!(out, "static OP_{id}_REGIONS: &[RegionInfo] = &[");
        for r in &op.regions {
            let _ = writeln!(
                out,
                "    RegionInfo {{ name: {}, kind: {} }},",
                rstr(&r.name),
                rstr(&r.kind)
            );
        }
        out.push_str("];\n");
        out.push_str("#[rustfmt::skip]\n");
        let _ = writeln!(out, "static OP_{id}_SUCCESSORS: &[RegionInfo] = &[");
        for r in &op.successors {
            let _ = writeln!(
                out,
                "    RegionInfo {{ name: {}, kind: {} }},",
                rstr(&r.name),
                rstr(&r.kind)
            );
        }
        out.push_str("];\n#[rustfmt::skip]\n");
        let _ = writeln!(
            out,
            "static OP_{id}_TRAITS: &[&str] = &[{}];",
            op.traits
                .iter()
                .map(|t| rstr(t))
                .collect::<Vec<_>>()
                .join(", ")
        );
        out.push_str("#[rustfmt::skip]\n");
        let required_attrs: Vec<String> = op
            .attrs
            .iter()
            .filter(|a| !a.optional)
            .map(|a| rstr(&a.name))
            .collect();
        let _ = writeln!(
            out,
            "static OP_{id}_REQUIRED_ATTRS: &[&str] = &[{}];",
            required_attrs.join(", ")
        );
        out.push_str("#[rustfmt::skip]\n#[allow(non_snake_case)]\n");
        let _ = writeln!(
            out,
            "fn lookup_{id}_attr(key: &str) -> Option<&'static StorageColumnInfo> {{"
        );
        out.push_str("    match key {\n");
        for (index, attr) in op.attrs.iter().enumerate() {
            let _ = writeln!(
                out,
                "        {} => Some(&OP_{id}_ATTRS[{index}]),",
                rstr(&attr.name)
            );
        }
        out.push_str("        _ => None,\n    }\n}\n");
    }
    out.push_str("\n#[rustfmt::skip]\npub static OPS: &[OpInfo] = &[\n");
    for op in &schema.ops {
        let id = ident(&op.name);
        let has_algorithm_options = op
            .attrs
            .iter()
            .any(|a| a.kind == "algorithm" && a.name == "engine")
            && op.attrs.iter().any(|a| a.name == "options");
        let _ = writeln!(
            out,
            "    OpInfo {{ name: {}, dialect: {}, mnemonic: {}, traits: OP_{id}_TRAITS, operands: OP_{id}_OPERANDS, results: OP_{id}_RESULTS, attrs: OP_{id}_ATTRS, required_attrs: OP_{id}_REQUIRED_ATTRS, regions: OP_{id}_REGIONS, successors: OP_{id}_SUCCESSORS, assembly_format: {}, portability: {}, has_verifier: {}, has_algorithm_options: {}, attr_lookup: lookup_{id}_attr }},",
            rstr(&op.name),
            rstr(&op.dialect),
            rstr(&op.mnemonic),
            rstr(&op.assembly_format),
            rstr(&op.portability),
            op.has_verifier,
            has_algorithm_options
        );
    }
    out.push_str("];\n\n#[rustfmt::skip]\npub fn lookup(name: &str) -> Option<&'static OpInfo> {\n    OPS.binary_search_by(|op| op.name.cmp(name)).ok().map(|i| &OPS[i])\n}\n");
    render_verifier_schema(&mut out, schema, &attr_index);
    out.push_str("\n#[rustfmt::skip]\npub fn attr_type(kind: &str) -> Option<&'static AttrTypeInfo> {\n    ATTRS.binary_search_by(|a| a.name.cmp(kind)).ok().map(|i| &ATTRS[i])\n}\n");
    render_storage_schema(&mut out, schema);
    render_record_accessors(&mut out, schema);
    render_interned_ids(&mut out, schema);
    render_op_interfaces(&mut out, schema);
    out
}

fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            if upper {
                out.push(ch.to_ascii_uppercase());
            } else {
                out.push(ch);
            }
            upper = false;
        } else {
            upper = true;
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'O');
    }
    out
}

/// Op interfaces (T-024): declared membership from `.td`, emitted as marker
/// traits, per-op impl markers, a name -> `InterfaceSet` dispatch table and a
/// named `OpKind` enum so consumers never match op-name string prefixes.
fn render_op_interfaces(out: &mut String, schema: &Schema) {
    let interface_bits = |op: &Op| -> u16 {
        let mut bits = 0u16;
        for name in &op.interfaces {
            if let Some(index) = schema.interfaces.iter().position(|(n, _)| n == name) {
                bits |= 1u16 << index;
            }
        }
        bits
    };

    out.push_str("\n#[rustfmt::skip]\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]\n#[repr(u8)]\n");
    out.push_str("pub enum OpInterfaceId {\n");
    for (index, (name, _)) in schema.interfaces.iter().enumerate() {
        let _ = writeln!(out, "    {name} = {index},");
    }
    out.push_str("}\n\n#[rustfmt::skip]\n#[derive(Debug, Clone, Copy)]\npub struct InterfaceInfo {\n    pub id: OpInterfaceId,\n    pub name: &'static str,\n    pub summary: &'static str,\n}\n\n");
    out.push_str("#[rustfmt::skip]\npub static INTERFACES: &[InterfaceInfo] = &[\n");
    for (name, summary) in &schema.interfaces {
        let _ = writeln!(
            out,
            "    InterfaceInfo {{ id: OpInterfaceId::{name}, name: {}, summary: {} }},",
            rstr(name),
            rstr(summary)
        );
    }
    out.push_str("];\n\n#[rustfmt::skip]\nimpl OpInterfaceId {\n    pub const ALL: &'static [OpInterfaceId] = &[");
    for (index, (name, _)) in schema.interfaces.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("OpInterfaceId::{name}"));
    }
    out.push_str("];\n\n    pub const fn bit(self) -> u16 {\n        (1u16) << (self as u8)\n    }\n\n    pub fn name(self) -> &'static str {\n        INTERFACES[self as usize].name\n    }\n\n    pub fn from_name(name: &str) -> Option<Self> {\n        INTERFACES.iter().find(|i| i.name == name).map(|i| i.id)\n    }\n\n    pub fn info(self) -> &'static InterfaceInfo {\n        &INTERFACES[self as usize]\n    }\n}\n\n");

    out.push_str("#[rustfmt::skip]\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]\npub struct InterfaceSet(u16);\n\n#[rustfmt::skip]\nimpl InterfaceSet {\n    pub const EMPTY: Self = Self(0);\n\n    pub const fn from_bits(bits: u16) -> Self {\n        Self(bits)\n    }\n\n    pub const fn bits(self) -> u16 {\n        self.0\n    }\n\n    pub const fn is_empty(self) -> bool {\n        self.0 == 0\n    }\n\n    pub const fn contains(self, interface: OpInterfaceId) -> bool {\n        self.0 & interface.bit() != 0\n    }\n\n    pub const fn insert(self, interface: OpInterfaceId) -> Self {\n        Self(self.0 | interface.bit())\n    }\n}\n\n#[rustfmt::skip]\nimpl core::ops::BitOr for InterfaceSet {\n    type Output = Self;\n\n    fn bitor(self, rhs: Self) -> Self {\n        Self(self.0 | rhs.0)\n    }\n}\n\n");

    for (name, summary) in &schema.interfaces {
        let _ = writeln!(
            out,
            "/// Marker interface: {summary}\npub trait {name} {{}}\n"
        );
    }

    for op in schema.ops.iter().filter(|op| !op.interfaces.is_empty()) {
        let marker = format!("Op{}Op", camel(&op.name));
        let _ = writeln!(
            out,
            "/// Marker impl for `{}`.\n#[rustfmt::skip]\npub struct {marker};\n",
            op.name
        );
        for name in &op.interfaces {
            let _ = writeln!(out, "impl {name} for {marker} {{}}");
        }
        out.push('\n');
    }

    out.push_str("#[rustfmt::skip]\nstatic OP_INTERFACE_TABLE: &[(&str, u16)] = &[\n");
    for op in &schema.ops {
        let _ = writeln!(
            out,
            "    ({}, 0b{:0width$b}),",
            rstr(&op.name),
            interface_bits(op),
            width = schema.interfaces.len().max(1)
        );
    }
    out.push_str("];\n\n#[rustfmt::skip]\npub fn op_interfaces(name: &str) -> InterfaceSet {\n    OP_INTERFACE_TABLE\n        .binary_search_by(|(op, _)| op.cmp(&name))\n        .map(|index| InterfaceSet::from_bits(OP_INTERFACE_TABLE[index].1))\n        .unwrap_or(InterfaceSet::EMPTY)\n}\n\n#[rustfmt::skip]\npub fn has_interface(name: &str, interface: OpInterfaceId) -> bool {\n    op_interfaces(name).contains(interface)\n}\n\n");

    for (name, _) in &schema.interfaces {
        let _ = writeln!(
            out,
            "#[rustfmt::skip]\nstatic OPS_WITH_{}: &[&str] = &[",
            ident(name)
        );
        for op in schema
            .ops
            .iter()
            .filter(|op| op.interfaces.iter().any(|i| i == name))
        {
            let _ = writeln!(out, "    {},", rstr(&op.name));
        }
        out.push_str("];\n");
    }
    out.push_str("\n#[rustfmt::skip]\npub fn ops_with_interface(interface: OpInterfaceId) -> &'static [&'static str] {\n    match interface {\n");
    for (name, _) in &schema.interfaces {
        let _ = writeln!(
            out,
            "        OpInterfaceId::{name} => OPS_WITH_{},",
            ident(name)
        );
    }
    out.push_str("    }\n}\n\n");

    out.push_str("#[rustfmt::skip]\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]\npub enum OpKind {\n");
    for op in &schema.ops {
        let _ = writeln!(out, "    {},", camel(&op.name));
    }
    out.push_str("}\n\n#[rustfmt::skip]\nimpl OpKind {\n    pub fn from_name(name: &str) -> Option<Self> {\n        match name {\n");
    for op in &schema.ops {
        let _ = writeln!(
            out,
            "            {} => Some(Self::{}),",
            rstr(&op.name),
            camel(&op.name)
        );
    }
    out.push_str("            _ => None,\n        }\n    }\n\n    pub fn name(self) -> &'static str {\n        match self {\n");
    for op in &schema.ops {
        let _ = writeln!(
            out,
            "            Self::{} => {},",
            camel(&op.name),
            rstr(&op.name)
        );
    }
    out.push_str("        }\n    }\n\n    pub fn info(self) -> &'static OpInfo {\n        lookup(self.name()).expect(\"generated OpKind names are registered\")\n    }\n\n    pub fn interfaces(self) -> InterfaceSet {\n        op_interfaces(self.name())\n    }\n\n    pub fn has_interface(self, interface: OpInterfaceId) -> bool {\n        self.interfaces().contains(interface)\n    }\n}\n\n#[rustfmt::skip]\npub fn op_kind(name: &str) -> Option<OpKind> {\n    OpKind::from_name(name)\n}\n");
}

/// Closed interned-id enums for op kinds, attribute keys and types (T-020).
///
/// The numeric value is stable for a given schema hash and is only an interning
/// handle: output ordering/hashing must still follow the name (GOAL.md I8).
/// `Unknown = 0` is reserved so `Option`-free wire fields can use 0 as "none".
fn render_interned_ids(out: &mut String, schema: &Schema) {
    let op_names: Vec<&str> = schema.ops.iter().map(|op| op.name.as_str()).collect();
    let type_names: Vec<&str> = schema.types.iter().map(|(name, _)| name.as_str()).collect();
    let mut key_set = BTreeSet::new();
    for op in &schema.ops {
        for attr in &op.attrs {
            key_set.insert(attr.name.clone());
        }
    }
    for attr in &schema.attrs {
        for (key, _, _) in &attr.keys {
            key_set.insert(key.clone());
        }
    }
    let key_names: Vec<String> = key_set.into_iter().collect();
    render_id_enum(out, "OpKindId", "OP_KIND", &op_names);
    render_id_enum(out, "AttrKeyId", "ATTR_KEY", &key_names);
    render_id_enum(out, "TypeId", "TYPE", &type_names);
}

fn storage_kind(kind: &str) -> &'static str {
    match kind {
        "i64" => "I64",
        "f64" => "F64",
        "bool" => "Bool",
        "str" => "Str",
        "bytes" => "Bytes",
        "unit" => "Unit",
        "type" => "Type",
        "dict" => "Dict",
        "any" => "Any",
        "list" => "Array",
        k if k.starts_with("list<") => "Array",
        _ => "Complex",
    }
}

fn joined_keys(keys: &[(String, String, bool)]) -> String {
    keys.iter()
        .map(|(name, _, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn emit_enum_accepts(out: &mut String, attr: &AttrType) {
    let id = ident(&attr.name);
    let _ = writeln!(
        out,
        "#[rustfmt::skip]\n#[allow(non_snake_case)]\nfn enum_accepts_{id}(s: &str) -> bool {{"
    );
    if attr.open {
        out.push_str("    let _ = s;\n    true\n}\n");
    } else if attr.values.is_empty() {
        out.push_str("    let _ = s;\n    false\n}\n");
    } else {
        let mut unique: Vec<&str> = Vec::new();
        for value in &attr.values {
            if !unique.contains(&value.as_str()) {
                unique.push(value.as_str());
            }
        }
        let values = unique
            .iter()
            .map(|v| rstr(v))
            .collect::<Vec<_>>()
            .join(" | ");
        let _ = writeln!(out, "    matches!(s, {values})\n}}");
    }
}

fn emit_enum_verifier(out: &mut String, attr: &AttrType) {
    let id = ident(&attr.name);
    let type_name = rstr(&attr.name);
    let declared = rstr(&attr.values.join(", "));
    let _ = writeln!(
        out,
        "#[rustfmt::skip]\n#[allow(non_snake_case)]\nfn verify_attr_{id}(attr: &str, value: &crate::model::Attr, errors: &mut Vec<crate::verify::VerifyError>) {{\n    match value {{\n        crate::model::Attr::Str(s) if enum_accepts_{id}(s) => {{}}\n        crate::model::Attr::Str(s) => crate::verify::enum_attr_bad_value(attr, {type_name}, {declared}, s, errors),\n        other => crate::verify::enum_attr_bad_type(attr, {type_name}, other, errors),\n    }}\n}}"
    );
}

fn attr_type_by_name<'a>(
    schema: &'a Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    name: &str,
) -> Option<(usize, &'a AttrType)> {
    attr_index
        .get(name)
        .copied()
        .map(|index| (index, &schema.attrs[index]))
}

fn emit_struct_key_check(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    key: &str,
    kind: &str,
) {
    let key_lit = rstr(key);
    let indent = "            ";
    let kind_code = key_kind_name(kind, attr_index, schema);
    match kind_code {
        "Str" | "Bytes" | "Bool" | "I64" => {
            let primitive = match kind_code {
                "Str" => "str",
                "Bytes" => "bytes",
                "Bool" => "bool",
                _ => "i64",
            };
            let pattern = match kind_code {
                "Str" => "crate::model::Attr::Str(_)",
                "Bytes" => "crate::model::Attr::Bytes(_)",
                "Bool" => "crate::model::Attr::Bool(_)",
                _ => "crate::model::Attr::Int(_)",
            };
            let _ = writeln!(
                out,
                "{indent}if !matches!(v, {pattern}) {{\n{indent}    crate::verify::key_kind_error(attr, {key_lit}, {primitive:?}, v, errors);\n{indent}}}"
            );
        }
        "F64" => {
            let _ = writeln!(
                out,
                "{indent}match v {{\n{indent}    crate::model::Attr::Float(number) => {{\n{indent}        if !number.is_finite() {{\n{indent}            crate::verify::non_finite_key_error({key_lit}, errors);\n{indent}        }}\n{indent}    }}\n{indent}    other => crate::verify::key_kind_error(attr, {key_lit}, \"f64\", other, errors),\n{indent}}}"
            );
        }
        "List" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::check_key_list(attr, {key_lit}, v, errors);"
            );
        }
        "Dict" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::check_key_dict(attr, {key_lit}, v, errors);"
            );
        }
        "Any" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::check_key_any(attr, {key_lit}, v, errors);"
            );
        }
        "EnumAttr" => {
            if let Some((_, enum_attr)) = attr_type_by_name(schema, attr_index, kind) {
                let eid = ident(&enum_attr.name);
                let name_lit = rstr(&enum_attr.name);
                let declared = rstr(&enum_attr.values.join(", "));
                let _ = writeln!(
                    out,
                    "{indent}match v {{\n{indent}    crate::model::Attr::Str(s) if enum_accepts_{eid}(s) => {{}}\n{indent}    crate::model::Attr::Str(s) => crate::verify::key_enum_bad_value(attr, {key_lit}, {name_lit}, {declared}, s, errors),\n{indent}    other => crate::verify::key_enum_bad_type(attr, {key_lit}, {name_lit}, other, errors),\n{indent}}}"
                );
            }
        }
        "ListInner" => {
            let inner = kind
                .strip_prefix("list<")
                .and_then(|value| value.strip_suffix('>'))
                .unwrap_or("");
            let inner_lit = rstr(inner);
            if let Some((_, inner_attr)) = attr_type_by_name(schema, attr_index, inner) {
                match inner_attr.shape {
                    Some("Enum") => {
                        let iid = ident(&inner_attr.name);
                        let declared = rstr(&inner_attr.values.join(", "));
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::check_key_list_enum(attr, {key_lit}, v, {inner_lit}, {declared}, enum_accepts_{iid}, errors);"
                        );
                    }
                    Some("Struct") => {
                        let iid = ident(&inner_attr.name);
                        let declared = rstr(&joined_keys(&inner_attr.keys));
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::check_key_list_struct(attr, {key_lit}, v, {inner_lit}, {declared}, verify_attr_{iid}, errors);"
                        );
                    }
                    _ => {
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::check_key_list_opaque(attr, {key_lit}, v, {inner_lit}, errors);"
                        );
                    }
                }
            } else {
                let _ = writeln!(
                    out,
                    "{indent}crate::verify::check_key_list_primitive(attr, {key_lit}, v, {inner_lit}, errors);"
                );
            }
        }
        _ => {}
    }
}

fn emit_struct_verifier(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    attr: &AttrType,
) {
    let id = ident(&attr.name);
    let type_name = rstr(&attr.name);
    let declared = rstr(&joined_keys(&attr.keys));
    let required_keys: Vec<(usize, &str)> = attr
        .keys
        .iter()
        .enumerate()
        .filter(|(_, (_, _, required))| *required)
        .map(|(index, (name, _, _))| (index, name.as_str()))
        .collect();
    let _ = writeln!(
        out,
        "#[rustfmt::skip]\n#[allow(non_snake_case)]\nfn verify_attr_{id}(attr: &str, value: &crate::model::Attr, errors: &mut Vec<crate::verify::VerifyError>) {{\n    let crate::model::Attr::Dict(map) = value else {{\n        crate::verify::struct_type_error(attr, {type_name}, {declared}, value, errors);\n        return;\n    }};"
    );
    for index in 0..required_keys.len() {
        let _ = writeln!(out, "    let mut seen_{index} = false;");
    }
    let mut seen_for_key = vec![None; attr.keys.len()];
    for (slot, (key_index, _)) in required_keys.iter().enumerate() {
        seen_for_key[*key_index] = Some(slot);
    }
    out.push_str("    for (k, v) in map {\n        match k.as_str() {\n");
    for (key_index, (name, kind, _)) in attr.keys.iter().enumerate() {
        let key_lit = rstr(name);
        let _ = writeln!(out, "            {key_lit} => {{");
        if let Some(slot) = seen_for_key[key_index] {
            let _ = writeln!(out, "                seen_{slot} = true;");
        }
        emit_struct_key_check(out, schema, attr_index, name, kind);
        out.push_str("            }\n");
    }
    if attr.open {
        out.push_str("            _ => crate::verify::check_open_extra(attr, k, v, errors),\n");
    } else {
        let _ = writeln!(
            out,
            "            _ => crate::verify::undeclared_key_error(attr, k, {type_name}, {declared}, errors),"
        );
    }
    out.push_str("        }\n    }\n");
    for (slot, (_, name)) in required_keys.iter().enumerate() {
        let _ = writeln!(
            out,
            "    if !seen_{slot} {{\n        crate::verify::missing_required_key(attr, {}, {type_name}, errors);\n    }}",
            rstr(name)
        );
    }
    out.push_str("}\n");
}

fn emit_op_attr_check(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    attr: &AttrPort,
) {
    let indent = "                ";
    let check_scalar = |out: &mut String, pattern: &str, kind: &str| {
        let _ = writeln!(
            out,
            "{indent}if !matches!(value, {pattern}) {{\n{indent}    crate::verify::attr_kind_error(key, {kind:?}, value, errors);\n{indent}}}"
        );
    };
    match storage_kind(&attr.kind) {
        "I64" => check_scalar(out, "crate::model::Attr::Int(_)", "i64"),
        "F64" => {
            let _ = writeln!(
                out,
                "{indent}match value {{\n{indent}    crate::model::Attr::Float(number) => {{\n{indent}        if !number.is_finite() {{\n{indent}            crate::verify::non_finite_attr_error(key, errors);\n{indent}        }}\n{indent}    }}\n{indent}    other => crate::verify::attr_kind_error(key, \"f64\", other, errors),\n{indent}}}"
            );
        }
        "Bool" => check_scalar(out, "crate::model::Attr::Bool(_)", "bool"),
        "Str" => check_scalar(out, "crate::model::Attr::Str(_)", "str"),
        "Bytes" => check_scalar(out, "crate::model::Attr::Bytes(_)", "bytes"),
        "Unit" => check_scalar(out, "crate::model::Attr::Unit", "unit"),
        "Type" => check_scalar(out, "crate::model::Attr::Type(_)", "type"),
        _ => {
            if let Some((_, attr_type)) = attr_type_by_name(schema, attr_index, &attr.kind) {
                match attr_type.shape {
                    Some("Enum") | Some("Struct") => {
                        let id = ident(&attr_type.name);
                        let _ = writeln!(out, "{indent}verify_attr_{id}(key, value, errors);");
                    }
                    _ => {
                        let kind_lit = rstr(&attr.kind);
                        if attr.kind.starts_with("list<") {
                            let _ = writeln!(
                                out,
                                "{indent}crate::verify::check_opaque_list(key, value, {kind_lit}, errors);"
                            );
                        } else {
                            let _ = writeln!(
                                out,
                                "{indent}crate::verify::check_opaque_other(key, value, {kind_lit}, errors);"
                            );
                        }
                    }
                }
            } else {
                let kind_lit = rstr(&attr.kind);
                if attr.kind.starts_with("list<") {
                    let _ = writeln!(
                        out,
                        "{indent}crate::verify::check_opaque_list(key, value, {kind_lit}, errors);"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "{indent}crate::verify::check_opaque_other(key, value, {kind_lit}, errors);"
                    );
                }
            }
        }
    }
}

fn emit_op_verifier(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    index: usize,
    op: &Op,
) {
    let _ = writeln!(
        out,
        "#[rustfmt::skip]\n#[allow(non_snake_case)]\nfn verify_op_{index}<'a, 'b>(op: &'a crate::model::Operation, scope: &crate::verify::Scope<'b>, errors: &mut Vec<crate::verify::VerifyError>) -> Option<&'a str> {{"
    );
    let _ = writeln!(
        out,
        "    crate::verify::verify_op_structure(op, scope, &OPS[{index}], errors);"
    );
    out.push_str("    let mut own_id: Option<&'a str> = None;\n");
    let required: Vec<(usize, &str)> = op
        .attrs
        .iter()
        .enumerate()
        .filter(|(_, attr)| !attr.optional)
        .map(|(attr_index, attr)| (attr_index, attr.name.as_str()))
        .collect();
    let mut seen_for_attr = vec![None; op.attrs.len()];
    for (slot, (attr_index, _)) in required.iter().enumerate() {
        seen_for_attr[*attr_index] = Some(slot);
        let _ = writeln!(out, "    let mut seen_{slot} = false;");
    }
    let id_refs: Vec<(usize, &str)> = if op.has_verifier {
        op.attrs
            .iter()
            .enumerate()
            .filter(|(_, attr)| attr.name != "id" && attr.name.ends_with("_id"))
            .map(|(attr_index, attr)| (attr_index, attr.name.as_str()))
            .collect()
    } else {
        Vec::new()
    };
    let mut id_ref_for_attr = vec![None; op.attrs.len()];
    for (slot, (attr_index, _)) in id_refs.iter().enumerate() {
        id_ref_for_attr[*attr_index] = Some(slot);
        let _ = writeln!(out, "    let mut id_ref_{slot}: Option<&'a str> = None;");
    }
    out.push_str("    for (key, value) in &op.attrs {\n        match key.as_str() {\n");
    let has_id_attr = op.attrs.iter().any(|attr| attr.name == "id");
    let has_metadata_attr = op.attrs.iter().any(|attr| attr.name == "metadata");
    if !has_id_attr {
        out.push_str("            \"id\" => {\n                if let crate::model::Attr::Str(s) = value {\n                    own_id = Some(s.as_str());\n                }\n                crate::verify::unknown_attribute(key, errors);\n            }\n");
    }
    if op.dialect == "layout" && !has_metadata_attr {
        out.push_str("            \"metadata\" => {\n                if let crate::model::Attr::Dict(meta) = value {\n                    crate::verify::check_metadata_blobs(meta, errors);\n                }\n                crate::verify::unknown_attribute(key, errors);\n            }\n");
    }
    for (column_index, attr) in op.attrs.iter().enumerate() {
        let _ = writeln!(out, "            {} => {{", rstr(&attr.name));
        if let Some(slot) = seen_for_attr[column_index] {
            let _ = writeln!(out, "                seen_{slot} = true;");
        }
        if attr.name == "id" {
            out.push_str("                if let crate::model::Attr::Str(s) = value {\n                    own_id = Some(s.as_str());\n                }\n");
        }
        if let Some(slot) = id_ref_for_attr[column_index] {
            let _ = writeln!(
                out,
                "                if let crate::model::Attr::Str(s) = value {{\n                    id_ref_{slot} = Some(s.as_str());\n                }}"
            );
        }
        emit_op_attr_check(out, schema, attr_index, attr);
        if op.dialect == "layout" && attr.name == "metadata" {
            out.push_str("                if let crate::model::Attr::Dict(meta) = value {\n                    crate::verify::check_metadata_blobs(meta, errors);\n                }\n");
        }
        out.push_str("            }\n");
    }
    if op.has_verifier {
        out.push_str("            _ if key.starts_with(\"discardable.\") => {\n                crate::verify::check_unknown_id_reference(op, key, value, errors);\n            }\n            _ => {\n                crate::verify::unknown_attribute(key, errors);\n                crate::verify::check_unknown_id_reference(op, key, value, errors);\n            }\n");
    } else {
        out.push_str("            _ if key.starts_with(\"discardable.\") => {}\n            _ => crate::verify::unknown_attribute(key, errors),\n");
    }
    out.push_str("        }\n    }\n");
    let has_algorithm_options = op
        .attrs
        .iter()
        .any(|a| a.kind == "algorithm" && a.name == "engine")
        && op.attrs.iter().any(|a| a.name == "options");
    if has_algorithm_options {
        let _ = writeln!(
            out,
            "    crate::verify::check_algorithm_options(op, &OPS[{index}], errors);"
        );
    }
    for (slot, (_, name)) in required.iter().enumerate() {
        let _ = writeln!(
            out,
            "    if !seen_{slot} {{\n        crate::verify::missing_required_attribute({}, errors);\n    }}",
            rstr(name)
        );
    }
    if op.has_verifier {
        for (slot, (_, name)) in id_refs.iter().enumerate() {
            let name_lit = rstr(name);
            let _ = writeln!(
                out,
                "    if let Some(own) = own_id\n        && let Some(reference) = id_ref_{slot}\n        && reference == own\n    {{\n        crate::verify::self_reference_error(&op.name, {name_lit}, own, errors);\n    }}"
            );
        }
    }
    out.push_str("    own_id\n}\n");
}

fn emit_chunk_struct_key_check(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    key: &str,
    kind: &str,
) {
    let key_lit = rstr(key);
    let indent = "                ";
    let kind_code = key_kind_name(kind, attr_index, schema);
    match kind_code {
        "Str" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_key_str(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "Bytes" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_key_bytes(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "Bool" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_key_bool(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "I64" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_key_i64(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "F64" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_key_f64(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "List" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::check_key_list(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "Dict" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::check_key_dict(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "Any" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::check_key_any(attr, {key_lit}, item, cursor, errors)?;"
            );
        }
        "EnumAttr" => {
            if let Some((_, enum_attr)) = attr_type_by_name(schema, attr_index, kind) {
                let eid = ident(&enum_attr.name);
                let name_lit = rstr(&enum_attr.name);
                let declared = rstr(&enum_attr.values.join(", "));
                let _ = writeln!(
                    out,
                    "{indent}crate::verify::chunks::check_key_enum(attr, {key_lit}, {name_lit}, {declared}, enum_accepts_{eid}, item, cursor, errors)?;"
                );
            } else {
                let _ = writeln!(
                    out,
                    "{indent}crate::verify::chunks::skip_children(item, cursor)?;"
                );
            }
        }
        "ListInner" => {
            let inner = kind
                .strip_prefix("list<")
                .and_then(|value| value.strip_suffix('>'))
                .unwrap_or("");
            let inner_lit = rstr(inner);
            if let Some((_, inner_attr)) = attr_type_by_name(schema, attr_index, inner) {
                match inner_attr.shape {
                    Some("Enum") => {
                        let iid = ident(&inner_attr.name);
                        let declared = rstr(&inner_attr.values.join(", "));
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::chunks::check_key_list_enum(attr, {key_lit}, {inner_lit}, {declared}, enum_accepts_{iid}, item, cursor, errors)?;"
                        );
                    }
                    Some("Struct") => {
                        let iid = ident(&inner_attr.name);
                        let declared = rstr(&joined_keys(&inner_attr.keys));
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::chunks::check_key_list_struct(attr, {key_lit}, {inner_lit}, {declared}, item, cursor, errors, verify_chunk_attr_{iid})?;"
                        );
                    }
                    _ => {
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::chunks::check_key_list_opaque(attr, {key_lit}, {inner_lit}, item, cursor, errors)?;"
                        );
                    }
                }
            } else {
                let _ = writeln!(
                    out,
                    "{indent}crate::verify::chunks::check_key_list_primitive(attr, {key_lit}, {inner_lit}, item, cursor, errors)?;"
                );
            }
        }
        _ => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::skip_children(item, cursor)?;"
            );
        }
    }
}

fn emit_chunk_struct_verifier(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    key_ids: &std::collections::BTreeMap<String, u16>,
    attr: &AttrType,
) {
    let id = ident(&attr.name);
    let type_name = rstr(&attr.name);
    let declared = rstr(&joined_keys(&attr.keys));
    let required_keys: Vec<(usize, &str)> = attr
        .keys
        .iter()
        .enumerate()
        .filter(|(_, (_, _, required))| *required)
        .map(|(index, (name, _, _))| (index, name.as_str()))
        .collect();
    let _ = writeln!(
        out,
        "#[rustfmt::skip]\n#[allow(non_snake_case)]\nfn verify_chunk_attr_{id}<'m, 'a>(attr: &str, value: crate::verify::chunks::Val<'m, 'a>, cursor: &mut u32, check_blobs: bool, errors: &mut Vec<crate::verify::VerifyError>) -> Result<(), crate::ir::ChunkError> {{"
    );
    let _ = writeln!(
        out,
        "    if !value.is_dict()? {{\n        crate::verify::chunks::struct_type_error(attr, {type_name}, {declared}, value, errors);\n        crate::verify::chunks::skip_children(value, cursor)?;\n        return Ok(());\n    }}"
    );
    for index in 0..required_keys.len() {
        let _ = writeln!(out, "    let mut seen_{index} = false;");
    }
    out.push_str("    let mut has_blob = false;\n");
    out.push_str("    let mut remaining = value.dict_len()?;\n");
    out.push_str("    while remaining > 0 {\n");
    out.push_str("        remaining -= 1;\n");
    out.push_str("        let (key_id, key_symbol, item) = value.next_dict_entry(cursor)?;\n");
    out.push_str("        match key_id {\n");
    let mut seen_for_key = vec![None; attr.keys.len()];
    for (slot, (key_index, _)) in required_keys.iter().enumerate() {
        seen_for_key[*key_index] = Some(slot);
    }
    for (key_index, (name, kind, _)) in attr.keys.iter().enumerate() {
        let key_id = *key_ids.get(name).expect("struct key has an AttrKeyId");
        let _ = writeln!(out, "            {key_id} => {{");
        if let Some(slot) = seen_for_key[key_index] {
            let _ = writeln!(out, "                seen_{slot} = true;");
        }
        emit_chunk_struct_key_check(out, schema, attr_index, name, kind);
        out.push_str("            }\n");
    }
    if attr.open {
        out.push_str("            _ => {\n                let key = item.key_name(key_symbol)?;\n                if check_blobs && crate::verify::chunks::is_private_blob(key) {\n                    has_blob = true;\n                }\n                crate::verify::chunks::check_open_extra(attr, key, item, cursor, errors)?;\n            }\n");
    } else {
        let _ = writeln!(
            out,
            "            _ => {{\n                let key = item.key_name(key_symbol)?;\n                if check_blobs && crate::verify::chunks::is_private_blob(key) {{\n                    has_blob = true;\n                }}\n                crate::verify::undeclared_key_error(attr, key, {type_name}, {declared}, errors);\n                crate::verify::chunks::skip_children(item, cursor)?;\n            }}"
        );
    }
    out.push_str("        }\n    }\n");
    for (slot, (_, name)) in required_keys.iter().enumerate() {
        let _ = writeln!(
            out,
            "    if !seen_{slot} {{\n        crate::verify::missing_required_key(attr, {}, {type_name}, errors);\n    }}",
            rstr(name)
        );
    }
    out.push_str("    if has_blob {\n        crate::verify::chunks::check_metadata_blobs(value, errors)?;\n    }\n    Ok(())\n}\n");
}

fn emit_chunk_op_attr_check(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    op: &Op,
    attr: &AttrPort,
) {
    let indent = "                    ";
    let key_lit = rstr(&attr.name);
    match storage_kind(&attr.kind) {
        "I64" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_i64({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        "F64" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_f64({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        "Bool" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_bool({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        "Str" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_str({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        "Bytes" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_bytes({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        "Unit" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_unit({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        "Type" => {
            let _ = writeln!(
                out,
                "{indent}crate::verify::chunks::expect_attr_type({key_lit}, value, &mut cursor, errors)?;"
            );
        }
        _ => {
            if let Some((_, attr_type)) = attr_type_by_name(schema, attr_index, &attr.kind) {
                match attr_type.shape {
                    Some("Enum") => {
                        let id = ident(&attr_type.name);
                        let name_lit = rstr(&attr_type.name);
                        let declared = rstr(&attr_type.values.join(", "));
                        let _ = writeln!(
                            out,
                            "{indent}crate::verify::chunks::check_enum_value({key_lit}, {name_lit}, {declared}, enum_accepts_{id}, value, &mut cursor, errors)?;"
                        );
                    }
                    Some("Struct") => {
                        let id = ident(&attr_type.name);
                        let blobs = op.dialect == "layout" && attr.name == "metadata";
                        let _ = writeln!(
                            out,
                            "{indent}verify_chunk_attr_{id}({key_lit}, value, &mut cursor, {blobs}, errors)?;"
                        );
                    }
                    _ => {
                        let kind_lit = rstr(&attr.kind);
                        if attr.kind.starts_with("list<") {
                            let _ = writeln!(
                                out,
                                "{indent}crate::verify::chunks::check_opaque_list({key_lit}, value, {kind_lit}, &mut cursor, errors)?;"
                            );
                        } else {
                            let _ = writeln!(
                                out,
                                "{indent}crate::verify::chunks::check_opaque_other({key_lit}, value, {kind_lit}, &mut cursor, errors)?;"
                            );
                        }
                    }
                }
            } else {
                let kind_lit = rstr(&attr.kind);
                if attr.kind.starts_with("list<") {
                    let _ = writeln!(
                        out,
                        "{indent}crate::verify::chunks::check_opaque_list({key_lit}, value, {kind_lit}, &mut cursor, errors)?;"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "{indent}crate::verify::chunks::check_opaque_other({key_lit}, value, {kind_lit}, &mut cursor, errors)?;"
                    );
                }
            }
        }
    }
}

fn emit_chunk_op_verifier(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
    key_ids: &std::collections::BTreeMap<String, u16>,
    index: usize,
    op: &Op,
) {
    let _ = writeln!(
        out,
        "#[rustfmt::skip]\n#[allow(non_snake_case)]\nfn verify_chunk_op_{index}<'m, 'a, 's>(view: &'m crate::verify::chunks::ChunkView<'a>, record: &OperationRecord, op_name: &'a str, scope: &crate::verify::Scope<'s>, errors: &mut Vec<crate::verify::VerifyError>) -> Result<Option<&'a str>, crate::ir::ChunkError> {{"
    );
    let _ = writeln!(
        out,
        "    crate::verify::chunks::verify_op_structure(view, record, &OPS[{index}], scope, errors)?;"
    );
    out.push_str("    let _ = op_name;\n");
    out.push_str("    let mut own_id: Option<&'a str> = None;\n");
    let required: Vec<(usize, &str)> = op
        .attrs
        .iter()
        .enumerate()
        .filter(|(_, attr)| !attr.optional)
        .map(|(attr_index, attr)| (attr_index, attr.name.as_str()))
        .collect();
    let mut seen_for_attr = vec![None; op.attrs.len()];
    for (slot, (attr_index, _)) in required.iter().enumerate() {
        seen_for_attr[*attr_index] = Some(slot);
        let _ = writeln!(out, "    let mut seen_{slot} = false;");
    }
    let id_refs: Vec<(usize, &str)> = if op.has_verifier {
        op.attrs
            .iter()
            .enumerate()
            .filter(|(_, attr)| attr.name != "id" && attr.name.ends_with("_id"))
            .map(|(attr_index, attr)| (attr_index, attr.name.as_str()))
            .collect()
    } else {
        Vec::new()
    };
    let mut id_ref_for_attr = vec![None; op.attrs.len()];
    for (slot, (attr_index, _)) in id_refs.iter().enumerate() {
        id_ref_for_attr[*attr_index] = Some(slot);
        let _ = writeln!(out, "    let mut id_ref_{slot}: Option<&'a str> = None;");
    }
    out.push_str("    let attr_end = record.attr_start.checked_add(record.attr_count).ok_or(crate::ir::ChunkError::BadColumnBlock)?;\n");
    out.push_str("    let mut cursor = record.attr_start;\n");
    out.push_str("    while cursor < attr_end {\n        let (key_id, key_symbol, value) = view.attr_at(&mut cursor)?;\n        match key_id {\n");
    let has_id_attr = op.attrs.iter().any(|attr| attr.name == "id");
    let has_metadata_attr = op.attrs.iter().any(|attr| attr.name == "metadata");
    if !has_id_attr {
        let id = key_ids["id"];
        let _ = writeln!(
            out,
            "            {id} => {{\n                if let Some(s) = value.as_str()? {{\n                    own_id = Some(s);\n                }}\n                crate::verify::unknown_attribute(\"id\", errors);\n                crate::verify::chunks::skip_children(value, &mut cursor)?;\n            }}"
        );
    }
    if op.dialect == "layout" && !has_metadata_attr {
        let id = key_ids["metadata"];
        let _ = writeln!(
            out,
            "            {id} => {{\n                if value.is_dict()? {{\n                    crate::verify::chunks::check_metadata_blobs(value, errors)?;\n                }}\n                crate::verify::chunks::skip_children(value, &mut cursor)?;\n                crate::verify::unknown_attribute(\"metadata\", errors);\n            }}"
        );
    }
    for (column_index, attr) in op.attrs.iter().enumerate() {
        let key_id = *key_ids.get(&attr.name).expect("op attr has an AttrKeyId");
        let _ = writeln!(out, "            {key_id} => {{");
        if let Some(slot) = seen_for_attr[column_index] {
            let _ = writeln!(out, "                seen_{slot} = true;");
        }
        if attr.name == "id" {
            out.push_str("                if let Some(s) = value.as_str()? {\n                    own_id = Some(s);\n                }\n");
        }
        if let Some(slot) = id_ref_for_attr[column_index] {
            let _ = writeln!(
                out,
                "                if let Some(s) = value.as_str()? {{\n                    id_ref_{slot} = Some(s);\n                }}"
            );
        }
        emit_chunk_op_attr_check(out, schema, attr_index, op, attr);
        out.push_str("            }\n");
    }
    if op.has_verifier {
        out.push_str("            _ => {\n                let key = view.symbol(key_symbol)?;\n                if !key.starts_with(\"discardable.\") {\n                    crate::verify::unknown_attribute(key, errors);\n                }\n                crate::verify::chunks::check_unknown_id_reference(view, record, op_name, key, value, errors)?;\n                crate::verify::chunks::skip_children(value, &mut cursor)?;\n            }\n");
    } else {
        out.push_str("            _ => {\n                let key = view.symbol(key_symbol)?;\n                if !key.starts_with(\"discardable.\") {\n                    crate::verify::unknown_attribute(key, errors);\n                }\n                crate::verify::chunks::skip_children(value, &mut cursor)?;\n            }\n");
    }
    out.push_str("        }\n    }\n    if cursor != attr_end {\n        return Err(crate::ir::ChunkError::BadColumnBlock);\n    }\n");
    let has_algorithm_options = op
        .attrs
        .iter()
        .any(|a| a.kind == "algorithm" && a.name == "engine")
        && op.attrs.iter().any(|a| a.name == "options");
    if has_algorithm_options {
        out.push_str(
            "    crate::verify::chunks::check_algorithm_options_record(view, record, errors)?;\n",
        );
    }
    for (slot, (_, name)) in required.iter().enumerate() {
        let _ = writeln!(
            out,
            "    if !seen_{slot} {{\n        crate::verify::missing_required_attribute({}, errors);\n    }}",
            rstr(name)
        );
    }
    if op.has_verifier {
        for (slot, (_, name)) in id_refs.iter().enumerate() {
            let name_lit = rstr(name);
            let _ = writeln!(
                out,
                "    if let Some(own) = own_id\n        && let Some(reference) = id_ref_{slot}\n        && reference == own\n    {{\n        crate::verify::self_reference_error(op_name, {name_lit}, own, errors);\n    }}"
            );
        }
    }
    out.push_str("    Ok(own_id)\n}\n");
}

fn attr_key_ids(schema: &Schema) -> std::collections::BTreeMap<String, u16> {
    let mut key_set = BTreeSet::new();
    for op in &schema.ops {
        for attr in &op.attrs {
            key_set.insert(attr.name.clone());
        }
    }
    for attr in &schema.attrs {
        for (key, _, _) in &attr.keys {
            key_set.insert(key.clone());
        }
    }
    key_set
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            (
                name,
                u16::try_from(index + 1).expect("attr key id fits u16"),
            )
        })
        .collect()
}

fn render_verifier_schema(
    out: &mut String,
    schema: &Schema,
    attr_index: &std::collections::HashMap<&str, usize>,
) {
    let key_ids = attr_key_ids(schema);
    let mut fn_enums: BTreeSet<usize> = BTreeSet::new();
    let mut fn_structs: BTreeSet<usize> = BTreeSet::new();
    let mut enum_accepts: BTreeSet<usize> = BTreeSet::new();
    for op in &schema.ops {
        for attr in &op.attrs {
            if let Some((index, attr_type)) = attr_type_by_name(schema, attr_index, &attr.kind) {
                match attr_type.shape {
                    Some("Enum") => {
                        fn_enums.insert(index);
                        enum_accepts.insert(index);
                    }
                    Some("Struct") => {
                        fn_structs.insert(index);
                    }
                    _ => {}
                }
            }
        }
    }
    loop {
        let mut changed = false;
        let current: Vec<usize> = fn_structs.iter().copied().collect();
        for index in current {
            let attr = &schema.attrs[index];
            for (_, kind, _) in &attr.keys {
                match key_kind_name(kind, attr_index, schema) {
                    "EnumAttr" => {
                        if let Some((enum_index, _)) = attr_type_by_name(schema, attr_index, kind) {
                            changed |= enum_accepts.insert(enum_index);
                        }
                    }
                    "ListInner" => {
                        let inner = kind
                            .strip_prefix("list<")
                            .and_then(|value| value.strip_suffix('>'))
                            .unwrap_or("");
                        if let Some((inner_index, inner_attr)) =
                            attr_type_by_name(schema, attr_index, inner)
                        {
                            match inner_attr.shape {
                                Some("Enum") => {
                                    changed |= enum_accepts.insert(inner_index);
                                }
                                Some("Struct") => {
                                    changed |= fn_structs.insert(inner_index);
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !changed {
            break;
        }
    }
    for index in &enum_accepts {
        emit_enum_accepts(out, &schema.attrs[*index]);
    }
    for index in &fn_enums {
        emit_enum_verifier(out, &schema.attrs[*index]);
    }
    for index in &fn_structs {
        emit_struct_verifier(out, schema, attr_index, &schema.attrs[*index]);
    }
    out.push_str("\n#[rustfmt::skip]\npub type OpVerifier = for<'a, 'b> fn(&'a crate::model::Operation, &crate::verify::Scope<'b>, &mut Vec<crate::verify::VerifyError>) -> Option<&'a str>;\n");
    for (index, op) in schema.ops.iter().enumerate() {
        emit_op_verifier(out, schema, attr_index, index, op);
    }
    out.push_str(
        "\n#[rustfmt::skip]\nfn op_schema_index(name: &str) -> Option<usize> {\n    match name {\n",
    );
    for (index, op) in schema.ops.iter().enumerate() {
        let _ = writeln!(out, "        {} => Some({index}),", rstr(&op.name));
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out.push_str("\n#[rustfmt::skip]\npub static OP_VERIFIERS: &[OpVerifier] = &[\n");
    for index in 0..schema.ops.len() {
        let _ = writeln!(out, "    verify_op_{index},");
    }
    out.push_str("];\n");
    out.push_str("\n#[rustfmt::skip]\npub fn op_schema(name: &str) -> Option<(&'static OpInfo, OpVerifier)> {\n    let index = op_schema_index(name)?;\n    Some((&OPS[index], OP_VERIFIERS[index]))\n}\n");
    for index in &fn_structs {
        emit_chunk_struct_verifier(out, schema, attr_index, &key_ids, &schema.attrs[*index]);
    }
    for (index, op) in schema.ops.iter().enumerate() {
        emit_chunk_op_verifier(out, schema, attr_index, &key_ids, index, op);
    }
    out.push_str("\n#[rustfmt::skip]\npub(crate) type ChunkOpVerifier = for<'m, 'a, 's> fn(&'m crate::verify::chunks::ChunkView<'a>, &OperationRecord, &'a str, &crate::verify::Scope<'s>, &mut Vec<crate::verify::VerifyError>) -> Result<Option<&'a str>, crate::ir::ChunkError>;\n");
    out.push_str(
        "\n#[rustfmt::skip]\npub(crate) static CHUNK_OP_VERIFIERS: &[ChunkOpVerifier] = &[\n",
    );
    for index in 0..schema.ops.len() {
        let _ = writeln!(out, "    verify_chunk_op_{index},");
    }
    out.push_str("];\n");
    out.push_str("\n#[rustfmt::skip]\npub(crate) fn chunk_op_schema(name: &str) -> Option<(&'static OpInfo, ChunkOpVerifier)> {\n    let index = op_schema_index(name)?;\n    Some((&OPS[index], CHUNK_OP_VERIFIERS[index]))\n}\n");
}

/// Generated typed-storage column schema per op kind (T-021).
fn render_storage_schema(out: &mut String, schema: &Schema) {
    out.push_str("\n#[rustfmt::skip]\npub static OP_STORAGE: &[&[StorageColumnInfo]] = &[\n");
    for op in &schema.ops {
        let id = ident(&op.name);
        let _ = writeln!(out, "    OP_{id}_ATTRS,");
    }
    out.push_str("];\n\n#[rustfmt::skip]\npub fn op_storage(name: &str) -> Option<&'static [StorageColumnInfo]> {\n    let id = OpKindId::from_name(name)?;\n    let index = id.as_u16() as usize - 1;\n    OP_STORAGE.get(index).copied()\n}\n\n#[rustfmt::skip]\npub fn op_storage_kind(kind: OpKind) -> &'static [StorageColumnInfo] {\n    let index = OpKindId::from_name(kind.name()).expect(\"generated op kind is registered\") as usize - 1;\n    OP_STORAGE[index]\n}\n\n#[rustfmt::skip]\npub fn op_attr(op_name: &str, key: &str) -> Option<&'static AttrInfo> {\n    let attrs = lookup(op_name)?.attrs;\n    attrs\n        .binary_search_by(|attr| attr.name.cmp(key))\n        .ok()\n        .map(|index| &attrs[index])\n}\n");
}

fn record_snake(name: &str) -> String {
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

fn record_column_type(kind: &str) -> &'static str {
    match kind {
        "u8" => "U8",
        "u16" => "U16",
        "u32" => "U32",
        "u64" => "U64",
        "i32" => "I32",
        "i64" => "I64",
        "f64" => "F64",
        "bool" => "Bool",
        "symbol" => "Symbol",
        other => panic!("unknown record column kind {other}"),
    }
}

fn record_accessor_parts(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "u8" => ("u8", "u8_col", "set_u8_col"),
        "u16" => ("u16", "u16_col", "set_u16_col"),
        "u32" => ("u32", "u32_col", "set_u32_col"),
        "u64" => ("u64", "u64_col", "set_u64_col"),
        "i32" => ("i32", "i32_col", "set_i32_col"),
        "i64" => ("i64", "i64_col", "set_i64_col"),
        "f64" => ("f64", "f64_col", "set_f64_col"),
        "bool" => ("bool", "bool_col", "set_bool_col"),
        "symbol" => ("crate::ir::SymbolId", "symbol_col", "set_symbol_col"),
        other => panic!("unknown record column kind {other}"),
    }
}

fn rust_field(name: &str) -> String {
    if matches!(
        name,
        "as" | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
    ) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

/// Generated chunk record layout specs and typed accessors (T-023).
fn render_record_accessors(out: &mut String, schema: &Schema) {
    for record in &schema.records {
        let id = ident(&record.name);
        let _ = writeln!(
            out,
            "#[rustfmt::skip]\npub static {id}_RECORD_COLUMNS: &[crate::ir::ColumnSpec] = &["
        );
        for (name, kind) in &record.columns {
            let _ = writeln!(
                out,
                "    crate::ir::ColumnSpec::new({}, crate::ir::ColumnType::{}),",
                rstr(name),
                record_column_type(kind)
            );
        }
        out.push_str("];\n");
        for (index, (name, _)) in record.columns.iter().enumerate() {
            let _ = writeln!(
                out,
                "pub const {}_RECORD_{}_COL: usize = {index};",
                id,
                ident(name)
            );
        }
        let struct_name = format!("{}Record", record.name);
        let _ = writeln!(
            out,
            "#[rustfmt::skip]\n#[derive(Clone, Copy, Debug, PartialEq)]\npub struct {struct_name} {{"
        );
        for (name, kind) in &record.columns {
            let (ret, _, _) = record_accessor_parts(kind);
            let _ = writeln!(out, "    pub {}: {ret},", rust_field(name));
        }
        out.push_str("}\n");
    }
    out.push_str("\n#[rustfmt::skip]\npub fn record_columns(name: &str) -> Option<&'static [crate::ir::ColumnSpec]> {\n    match name {\n");
    for record in &schema.records {
        let snake = record_snake(&record.name);
        let id = ident(&record.name);
        let _ = writeln!(
            out,
            "        {} => Some({id}_RECORD_COLUMNS),",
            rstr(&snake)
        );
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out.push_str("\n#[rustfmt::skip]\npub fn record_chunk_kind(name: &str) -> Option<crate::ir::ChunkKind> {\n    match name {\n");
    for record in &schema.records {
        let snake = record_snake(&record.name);
        let _ = writeln!(
            out,
            "        {} => Some(crate::ir::ChunkKind::{}),",
            rstr(&snake),
            record.chunk_kind
        );
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out.push_str("\n#[rustfmt::skip]\nimpl<'a> crate::ir::ChunkRef<'a> {\n");
    for record in &schema.records {
        let prefix = record_snake(&record.name);
        for (index, (name, kind)) in record.columns.iter().enumerate() {
            let (ret, getter, _) = record_accessor_parts(kind);
            let _ = writeln!(
                out,
                "    pub fn {prefix}_record_{name}(&self, row: u32) -> Result<{ret}, crate::ir::ChunkError> {{\n        self.{getter}({index}, row)\n    }}"
            );
        }
        let struct_name = format!("{}Record", record.name);
        let _ = writeln!(
            out,
            "    pub fn {prefix}_record(&self, row: u32) -> Result<{struct_name}, crate::ir::ChunkError> {{\n        Ok({struct_name} {{"
        );
        for (name, _) in &record.columns {
            let _ = writeln!(
                out,
                "            {}: self.{prefix}_record_{name}(row)?,",
                rust_field(name)
            );
        }
        out.push_str("        })\n    }\n");
    }
    out.push_str("}\n\n#[rustfmt::skip]\nimpl crate::ir::ChunkBuilder {\n");
    for record in &schema.records {
        let prefix = record_snake(&record.name);
        for (index, (name, kind)) in record.columns.iter().enumerate() {
            let (ret, _, setter) = record_accessor_parts(kind);
            let _ = writeln!(
                out,
                "    pub fn set_{prefix}_record_{name}(&mut self, value: {ret}) -> Result<(), crate::ir::ChunkError> {{\n        self.{setter}({index}, value)\n    }}"
            );
        }
        let struct_name = format!("{}Record", record.name);
        let _ = writeln!(
            out,
            "    pub fn set_{prefix}_record(&mut self, record: &{struct_name}) -> Result<(), crate::ir::ChunkError> {{"
        );
        for (name, _) in &record.columns {
            let _ = writeln!(
                out,
                "        self.set_{prefix}_record_{name}(record.{})?;",
                rust_field(name)
            );
        }
        out.push_str("        Ok(())\n    }\n");
    }
    out.push_str("}\n");
}

fn render_id_enum(out: &mut String, enum_name: &str, prefix: &str, names: &[impl AsRef<str>]) {
    let names: Vec<&str> = names.iter().map(|name| name.as_ref()).collect();
    out.push_str("\n#[rustfmt::skip]\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]\n#[repr(u16)]\n");
    let _ = writeln!(out, "pub enum {enum_name} {{");
    out.push_str("    Unknown = 0,\n");
    for (index, _) in names.iter().enumerate() {
        let _ = writeln!(out, "    Id{index} = {},", index + 1);
    }
    out.push_str("}\n\n#[rustfmt::skip]\n");
    let _ = writeln!(out, "pub static {prefix}_NAMES: &[&str] = &[");
    out.push_str("    \"\",\n");
    for name in &names {
        let _ = writeln!(out, "    {},", rstr(name));
    }
    out.push_str("];\n\n#[rustfmt::skip]\n");
    let _ = writeln!(out, "impl {enum_name} {{");
    out.push_str("    pub fn from_name(name: &str) -> Option<Self> {\n");
    let _ = writeln!(
        out,
        "        {prefix}_NAMES[1..].binary_search(&name).ok().map(Self::from_index)"
    );
    out.push_str("    }\n\n    pub fn name(self) -> Option<&'static str> {\n        let index = self as usize;\n");
    let _ = writeln!(
        out,
        "        {prefix}_NAMES.get(index).copied().filter(|name| !name.is_empty())"
    );
    out.push_str("    }\n\n    pub fn as_u16(self) -> u16 {\n        self as u16\n    }\n\n");
    out.push_str("    fn from_index(index: usize) -> Self {\n        match index {\n");
    for (index, _) in names.iter().enumerate() {
        let _ = writeln!(out, "            {index} => Self::Id{index},");
    }
    out.push_str("            _ => Self::Unknown,\n        }\n    }\n\n");
    out.push_str("    pub fn from_u16(value: u16) -> Self {\n        match value {\n");
    out.push_str("            0 => Self::Unknown,\n");
    for (index, _) in names.iter().enumerate() {
        let _ = writeln!(out, "            {} => Self::Id{index},", index + 1);
    }
    out.push_str("            _ => Self::Unknown,\n        }\n    }\n}\n");
}

fn key_kind_name(
    kind: &str,
    attr_index: &std::collections::HashMap<&str, usize>,
    schema: &Schema,
) -> &'static str {
    match kind {
        "str" => return "Str",
        "bytes" => return "Bytes",
        "bool" => return "Bool",
        "i64" => return "I64",
        "f64" => return "F64",
        "list" => return "List",
        "dict" => return "Dict",
        "any" => return "Any",
        _ => {}
    }
    if kind.starts_with("list<") {
        return "ListInner";
    }
    if let Some(index) = attr_index.get(kind)
        && schema.attrs[*index].shape == Some("Enum")
    {
        return "EnumAttr";
    }
    "Other"
}

fn render_port(out: &mut String, p: &Port) {
    let types = p
        .types
        .iter()
        .map(|t| rstr(t))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(
        out,
        "    PortInfo {{ name: {}, types: &[{}], optional: {}, variadic: {} }},",
        rstr(&p.name),
        types,
        p.optional,
        p.variadic
    );
}
