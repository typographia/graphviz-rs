#![cfg(feature = "text-penrose")]
//! Regression tests for the opt-in Penrose text2ir frontend (G-T2I-07).
//!
//! The embedded trios are verbatim copies of the reference Penrose examples
//! (github.com/penrose/penrose @ d46d92b7b, MIT license):
//! packages/examples/src/{set-theory-domain/graph-domain,shape-spec}.

use drawing_ir::{
    Attr, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend, decode_bitcode,
    encode_bitcode, parse_generic, print_generic, render_svg_str, semantic_hash, text_to_ir,
    verify_module,
};
use graphviz::frontends::penrose::{
    FRONTEND_ALIASES, FRONTEND_DIALECT, FRONTEND_ID, PenroseFrontend, lower_penrose_to_draw,
    parse_and_render_penrose_svg, parse_penrose_bundle_to_module,
    parse_penrose_bundle_to_module_with_options, parse_penrose_to_draw_module, penrose_registry,
    register_penrose, register_penrose_frontend, render_penrose_module_svg,
};
use std::collections::BTreeMap;

const SET_DOMAIN: &str = r####"type Set

predicate Disjoint(Set s1, Set s2)
predicate Intersecting(Set s1, Set s2)
predicate Subset(Set s1, Set s2)
"####;

const SET_SUBSTANCE: &str = r####"Set A, B, C, D, E, F, G

Subset(B, A)
Subset(C, A)
Subset(D, B)
Subset(E, B)
Subset(F, C)
Subset(G, C)

Disjoint(E, D)
Disjoint(F, G)
Disjoint(B, C)

AutoLabel All
"####;

const SET_STYLE: &str = r####"canvas {
  width = 800
  height = 700
}

forall Set x {
  shape x.icon = Circle { }
  shape x.text = Equation {
    string : x.label
    fontSize : "32px"
  }
  ensure contains(x.icon, x.text)
  encourage norm(x.text.center - x.icon.center) == 0
  layer x.text above x.icon
}

forall Set x; Set y
where Subset(x, y) {
  ensure disjoint(y.text, x.icon, 10)
  ensure contains(y.icon, x.icon, 5)
  layer x.icon above y.icon
}

forall Set x; Set y
where Disjoint(x, y) {
  ensure disjoint(x.icon, y.icon)
}

forall Set x; Set y
where Intersecting(x, y) {
  ensure overlapping(x.icon, y.icon)
  ensure disjoint(y.text, x.icon)
  ensure disjoint(x.text, y.icon)
}
"####;

const GRAPH_DOMAIN: &str = r####"type Vertex
symmetric predicate Edge(Vertex, Vertex)
"####;

const GRAPH_SUBSTANCE: &str = r####"Vertex a, b, c, d

Edge(a, b)
Edge(a, c)
Edge(b, c)
Edge(b, d)

Label a "𝑎"
Label b "𝑏"
Label c "𝑐"
Label d "𝑑"
"####;

const GRAPH_STYLE: &str = r####"canvas {
  width = 400
  height = 400
}

layout = [dots, text]

color {
  black = #000000
  white = #ffffff
}

num {
  radius = 5
  labelDist = 5
  edgeDist = 100
  repelDist = 1.5 * edgeDist
  offset = 10
  loopRadius = 15
  pointerX = 6
  pointerY = 4
}

forall Vertex v {
  v.dot = Circle {
    center: (? in dots, ? in dots)
    r: num.radius
    fillColor : color.black
  }

  v.text = Text {
    string: v.label
    fillColor: color.black
    fontFamily: "serif"
    fontSize: "18px"
    strokeColor: color.white
    strokeWidth: 4
    paintOrder: "stroke"
  }
  v.halfSize = (v.text.width / 2, v.text.height / 2)
  v.bottomLeft = v.text.center - v.halfSize
  v.topRight = v.text.center + v.halfSize

  v.text above v.dot

  encourage shapeDistance(v.dot, v.text) == num.labelDist in text
}

forall Vertex u; Vertex v {
  d = vdist(u.dot.center, v.dot.center)
  dHat = num.repelDist
  -- equation 6 from https://ipc-sim.github.io/
  encourage minimal(max(0, -sqr(d - dHat) * log(d / dHat))) in dots

  ensure disjoint(u.text, v.text, num.labelDist) in text
}

forall Vertex u; Vertex v where Edge(u, v) as e {
  a = u.dot.center
  b = v.dot.center

  e.start = a
  e.end = b
  e.arrow = Line {
    start: a
    end: b
    strokeColor: color.black
  }

  e.arrow below u.dot
  e.arrow below v.dot

  encourage vdist(u.dot.center, v.dot.center) < num.edgeDist in dots
}

forall Vertex u; Vertex v where Edge(u, v) as e; u has label {
  encourage maximal(min(num.labelDist, rectLineDist(u.bottomLeft, u.topRight, e.start, e.end))) in text
}

forall Vertex u; Vertex v where Edge(u, v) as e; v has label {
  encourage maximal(min(num.labelDist, rectLineDist(v.bottomLeft, v.topRight, e.start, e.end))) in text
}

forall Vertex u; Vertex v; Vertex w where Edge(u, v) as e; w has label {
  encourage maximal(min(num.labelDist, rectLineDist(w.bottomLeft, w.topRight, e.start, e.end))) in text
}
"####;

const SHAPE_DOMAIN: &str = r####"type Shape
type Circle <: Shape
type Ellipse <: Shape
type Rectangle <: Shape
type Polygon <: Shape
type Polyline <: Shape
type Image <: Shape
type Equation <: Shape
type Text <: Shape
type Line <: Shape
type Path <: Shape
"####;

const SHAPE_SUBSTANCE: &str = r####"-- fill shapes
Rectangle Rectangle
Circle Circle
Ellipse Ellipse
Polygon Polygon
Image Image
-- outline shapes
Path Path
Line Line 
Equation Equation
Text Text
Polyline Polyline

AutoLabel All
"####;

const SHAPE_STYLE: &str = r####"canvas {
  width = 800
  height = 1200
}

const {
  ch = canvas.height
  cw = canvas.width
  -- grid
  gh = 200
  gw = 200
}

forall Shape s {
    s.center = (?, ?)
    s.text = Equation {
        center: s.center - (0, 70)
        string: "\text{" + s.label + "}"
    }
    s.container = Rectangle {
        center: s.center
        width: const.gw - 20
        height: const.gh - 20
        strokeWidth: 1
        strokeColor: none()
        fillColor: none()
    }
}

forall Circle e {
    e.center = (-const.cw / 6, 2*const.gh)
    e.icon = Circle {
        center: e.center
        r: const.gh/4
    }
}

forall Rectangle r {
    r.center = (-const.cw / 6, const.gh)
    r.icon = Rectangle { 
        center: r.center
        width: 200
        height: 100
    }
}

forall Ellipse e {
    e.center = (-const.cw / 6, 0)
    e.icon = Ellipse { 
        center: e.center
        rx: const.gw/2
        ry: const.gh/4
    }
}


forall Polygon j {
    c = (-const.cw / 6, -const.gh)
    u = 50
    j.center = c
	j.icon = Polygon { 
        points: ( c+(-u, 0), c+(0, u), c+(u, 0), c+(u/2, -u), c+(-u/2, -u) )
	}
}

forall Image i {
    i.center = (-const.cw / 6, -2*const.gh)
    i.icon = Image {
       href: "https://penrose.cs.cmu.edu/img/logo.svg"
       height: 100
       width: 100
       center: i.center
    }
}

forall Path a {
    c = (const.cw / 6, 2*const.gh)
    u = 50
    a.center = c
    a.icon = Path {
        d: pathFromPoints("closed", [ c+(-u, 0), c+(0, u), c+(u, 0), c+(u/2, -u), c+(-u/2, -u) ])
    }
}

forall Line l {
    l.center = (const.cw / 6, const.gh)
    l.icon = Line { 
        start: l.center - (50, 50) 
        end: l.center + (50, 50) 
    }
}

forall Polyline k {
    c = (const.cw / 6, 0)
    u = 50
    k.center = c
	k.icon = Polyline { 
        points: ( c+(-u, 0), c+(0, u), c+(u, 0), c+(u/2, -u), c+(-u/2, -u), c+(-u + 10, 0) )	
    }
}

forall Equation h {
    h.center = (const.cw / 6, -const.gh)
    h.icon = Equation { 
        string: "E = mc^2"
        center: h.center
    }
}

forall Text h {
    h.center = (const.cw / 6, -2*const.gh)
    h.icon = Text { 
        string: "Diagrams, not words"
        fontFamily: "Palatino"
        fontStyle: "italic"
        center: h.center
    }
}
"####;

fn push_section(out: &mut String, header: &str, body: &str) {
    out.push_str(header);
    out.push_str(body);
    if !body.ends_with('\n') {
        out.push('\n');
    }
}

fn bundle(domain: &str, substance: &str, style: &str) -> String {
    let mut out = String::new();
    push_section(&mut out, "--- domain ---\n", domain);
    push_section(&mut out, "--- substance ---\n", substance);
    push_section(&mut out, "--- style ---\n", style);
    out
}

fn trio(domain: &str, substance: &str, style: &str) -> String {
    bundle(domain, substance, style)
}

fn parse_ok(src: &str) -> Module {
    match parse_penrose_bundle_to_module(src) {
        Ok(module) => {
            verify_module(&module).unwrap_or_else(|e| panic!("IR must verify: {e:?}"));
            module
        }
        Err(err) => panic!("Penrose parse failed: {err}\n--- source ---\n{src}"),
    }
}

fn top<'a>(module: &'a Module, name: &str) -> &'a Operation {
    module
        .ops
        .iter()
        .find(|op| op.name == name)
        .unwrap_or_else(|| panic!("missing top-level op {name}"))
}

fn op_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn op_dict<'a>(op: &'a Operation, key: &str) -> &'a BTreeMap<String, Attr> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} missing dict attr '{key}': {other:?}", op.name),
    }
}

fn dict_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn dict_strs(map: &BTreeMap<String, Attr>, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(Attr::Array(items)) => items
            .iter()
            .filter_map(|v| match v {
                Attr::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn rule_ops(style: &Operation) -> Vec<&Operation> {
    style
        .regions
        .iter()
        .flat_map(|r| r.ops.iter())
        .filter(|op| op.name == "penrose.style_rule")
        .collect()
}

fn attr_dict<'a>(
    attrs: &'a BTreeMap<String, Attr>,
    key: &str,
) -> Option<&'a BTreeMap<String, Attr>> {
    match attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

#[test]
fn registry_id_aliases_dialect_and_duplicate_rejection() {
    let mut reg = FrontendRegistry::new();
    register_penrose(&mut reg).expect("register penrose");
    for name in ["penrose", "Penrose", " PENROSE ", "pen", "Penrose-DSL"] {
        let frontend = reg
            .resolve(name)
            .unwrap_or_else(|| panic!("resolve {name}"));
        assert_eq!(frontend.id(), FRONTEND_ID);
        assert_eq!(frontend.id(), "penrose");
        assert_eq!(frontend.dialect(), FRONTEND_DIALECT);
        assert_eq!(frontend.dialect(), "penrose");
        assert_eq!(frontend.aliases(), FRONTEND_ALIASES);
        assert!(frontend.aliases().contains(&"pen"));
        assert!(frontend.aliases().contains(&"penrose-dsl"));
    }
    let err = register_penrose_frontend(&mut reg).expect_err("duplicate registration");
    assert_eq!(err.frontend, "penrose");
    assert!(
        err.message.contains("already registered"),
        "{}",
        err.message
    );
    assert_eq!(reg.len(), 1);
    assert_eq!(PenroseFrontend.id(), "penrose");
    assert_eq!(PenroseFrontend.dialect(), "penrose");

    let src = format!(
        "--- domain ---\ntype T\n--- substance ---\nT x\n--- style ---\ncanvas {{ width = 100 height = 100 }}\nforall T a {{ shape a.icon = Circle {{ }} }}\n"
    );
    let direct = PenroseFrontend
        .parse(&src, &FrontendOptions::default())
        .expect("direct parse");
    verify_module(&direct).expect("direct verifies");
    let via_registry = text_to_ir(&reg, "pen", &src).expect("registry parse");
    assert_eq!(via_registry, direct);
    let err = reg
        .parse("missing", &src, &FrontendOptions::default())
        .expect_err("unknown frontend");
    assert!(err.message.contains("penrose"), "{}", err.message);
    assert_eq!(
        penrose_registry().resolve("penrose").map(|f| f.id()),
        Some("penrose")
    );
}

#[test]
fn reference_set_theory_euler_trio_parses_verified() {
    let src = trio(SET_DOMAIN, SET_SUBSTANCE, SET_STYLE);
    let module = parse_ok(&src);
    assert_eq!(module.ops.len(), 5);
    let domain = top(&module, "penrose.domain");
    let dprog = op_dict(domain, "program");
    assert_eq!(dict_strs(dprog, "types"), vec!["Set"]);
    assert_eq!(
        dict_strs(dprog, "predicates"),
        vec!["Disjoint", "Intersecting", "Subset"]
    );
    let dprov = op_dict(domain, "provenance");
    assert_eq!(dict_str(dprov, "raw_program"), Some(SET_DOMAIN));
    assert_eq!(dict_str(dprov, "source"), Some("domain"));
    assert_eq!(dict_str(dprov, "frontend"), Some("penrose"));

    let substance = top(&module, "penrose.substance");
    let sprog = op_dict(substance, "program");
    assert_eq!(
        sprog.get("declarations"),
        Some(&Attr::Array(vec![Attr::str("Set A, B, C, D, E, F, G")]))
    );
    let preds = dict_strs(sprog, "predicates");
    assert!(preds.contains(&"Subset(B, A)".to_string()), "{preds:?}");
    assert!(preds.contains(&"Disjoint(E, D)".to_string()), "{preds:?}");
    assert_eq!(dict_str(sprog, "autolabel"), Some("All"));
    let labels = op_dict(substance, "labels");
    for var in ["A", "B", "C", "D", "E", "F", "G"] {
        assert_eq!(labels.get(var), Some(&Attr::str(var)));
    }
    assert_eq!(
        dict_str(op_dict(substance, "provenance"), "raw_program"),
        Some(SET_SUBSTANCE)
    );

    let style = top(&module, "penrose.style");
    let style_prog = op_dict(style, "program");
    let canvas = attr_dict(style_prog, "canvas").expect("style program canvas");
    assert_eq!(canvas.get("width"), Some(&Attr::float(800.0)));
    assert_eq!(canvas.get("height"), Some(&Attr::float(700.0)));
    assert_eq!(dict_str(style_prog, "raw"), Some(SET_STYLE));
    let selectors = dict_strs(style_prog, "selectors");
    assert_eq!(selectors.len(), 4);
    assert_eq!(selectors[0], "forall Set x");
    assert!(selectors.iter().any(|s| s.contains("where Subset")));
    let kinds = dict_strs(style_prog, "shape_kinds");
    assert!(kinds.contains(&"Circle".to_string()), "{kinds:?}");
    assert!(kinds.contains(&"Equation".to_string()), "{kinds:?}");
    assert_eq!(
        dict_str(op_dict(style, "provenance"), "raw_program"),
        Some(SET_STYLE)
    );

    let rules = rule_ops(style);
    assert_eq!(rules.len(), 4);
    let first_sel = op_dict(rules[0], "selector");
    assert_eq!(dict_str(first_sel, "pattern"), Some("forall Set x"));
    assert_eq!(dict_str(first_sel, "where"), Some(""));
    let first_block = op_dict(rules[0], "block");
    let ensure = dict_strs(first_block, "ensure");
    assert_eq!(ensure, vec!["contains(x.icon, x.text)"]);
    let encourage = dict_strs(first_block, "encourage");
    assert!(
        encourage.iter().any(|s| s.contains("norm(x.text.center")),
        "{encourage:?}"
    );
    assert_eq!(dict_str(first_block, "layer"), Some("x.text above x.icon"));
    let subset_sel = op_dict(rules[1], "selector");
    assert_eq!(dict_str(subset_sel, "where"), Some("Subset(x, y)"));
    assert!(
        dict_str(subset_sel, "pattern")
            .unwrap()
            .contains("forall Set x; Set y")
    );

    let opt = top(&module, "penrose.optimize");
    let optimization = op_dict(opt, "optimization");
    assert!(!dict_strs(optimization, "constraints").is_empty());
    assert!(!dict_strs(optimization, "objectives").is_empty());
    assert_eq!(dict_str(optimization, "method"), Some("LBFGS"));
    let render = top(&module, "penrose.render");
    assert_eq!(op_str(render, "renderer"), Some("svg"));
    assert_eq!(render.results[0].1, drawing_ir::Type::new("draw.scene"));
}

#[test]
fn reference_graph_edge_trio_parses_verified() {
    let src = trio(GRAPH_DOMAIN, GRAPH_SUBSTANCE, GRAPH_STYLE);
    let module = parse_ok(&src);
    let domain = top(&module, "penrose.domain");
    let dprog = op_dict(domain, "program");
    assert_eq!(dict_strs(dprog, "types"), vec!["Vertex"]);
    assert_eq!(dict_strs(dprog, "predicates"), vec!["Edge"]);
    assert_eq!(
        dict_strs(op_dict(domain, "provenance"), "symmetric_predicates"),
        vec!["Edge"]
    );

    let substance = top(&module, "penrose.substance");
    let sprog = op_dict(substance, "program");
    assert!(dict_strs(sprog, "declarations").contains(&"Vertex a, b, c, d".to_string()));
    let preds = dict_strs(sprog, "predicates");
    assert_eq!(preds.len(), 4, "{preds:?}");
    assert!(preds.contains(&"Edge(a, b)".to_string()));
    let labels = op_dict(substance, "labels");
    assert_eq!(labels.len(), 4);
    assert!(labels.get("a").is_some());

    let style = top(&module, "penrose.style");
    let style_prog = op_dict(style, "program");
    let selectors = dict_strs(style_prog, "selectors");
    assert_eq!(selectors.len(), 6, "{selectors:?}");
    let kinds = dict_strs(style_prog, "shape_kinds");
    assert!(kinds.contains(&"Circle".to_string()));
    assert!(kinds.contains(&"Text".to_string()));
    assert!(kinds.contains(&"Line".to_string()));
    let namespaces = dict_strs(style_prog, "namespaces");
    assert!(namespaces.contains(&"color".to_string()));
    assert!(namespaces.contains(&"num".to_string()));
    let ns = attr_dict(style_prog, "namespace_assignments").expect("namespace assignments");
    let color = attr_dict(ns, "color").expect("color ns");
    assert_eq!(dict_str(color, "black"), Some("#000000"));
    let num = attr_dict(ns, "num").expect("num ns");
    assert_eq!(dict_str(num, "radius"), Some("5"));
    let rules = rule_ops(style);
    let edge_rule = rules
        .iter()
        .find(|op| dict_str(op_dict(op, "selector"), "where_predicate") == Some("Edge"))
        .expect("edge rule");
    let sel = op_dict(edge_rule, "selector");
    assert_eq!(dict_str(sel, "where_alias"), Some("e"));
    let block = op_dict(edge_rule, "block");
    let shapes = match block.get("shape_assignments") {
        Some(Attr::Array(items)) => items,
        _ => panic!("edge shapes"),
    };
    assert!(
        matches!(&shapes[0], Attr::Dict(m) if dict_str(m, "kind") == Some("Line") && dict_str(m, "root") == Some("e"))
    );
    let opt = top(&module, "penrose.optimize");
    let optimization = op_dict(opt, "optimization");
    assert!(!dict_strs(optimization, "constraints").is_empty());
    assert!(!dict_strs(optimization, "objectives").is_empty());
}

#[test]
fn reference_shapes_trio_parses_verified() {
    let src = trio(SHAPE_DOMAIN, SHAPE_SUBSTANCE, SHAPE_STYLE);
    let module = parse_ok(&src);
    let domain = top(&module, "penrose.domain");
    let dprog = op_dict(domain, "program");
    let types = dict_strs(dprog, "types");
    for ty in [
        "Shape",
        "Circle",
        "Ellipse",
        "Rectangle",
        "Polygon",
        "Polyline",
        "Image",
        "Equation",
        "Text",
        "Line",
        "Path",
    ] {
        assert!(
            types.contains(&ty.to_string()),
            "missing type {ty}: {types:?}"
        );
    }
    let hierarchy = attr_dict(op_dict(domain, "provenance"), "type_hierarchy").expect("hierarchy");
    assert!(
        matches!(hierarchy.get("Circle"), Some(Attr::Array(v)) if v.contains(&Attr::str("Shape")))
    );

    let substance = top(&module, "penrose.substance");
    let declarations = dict_strs(op_dict(substance, "program"), "declarations");
    assert!(declarations.contains(&"Rectangle Rectangle".to_string()));
    assert!(declarations.contains(&"Path Path".to_string()));
    assert!(declarations.contains(&"Text Text".to_string()));
    assert_eq!(
        dict_str(op_dict(substance, "program"), "autolabel"),
        Some("All")
    );

    let style = top(&module, "penrose.style");
    let style_prog = op_dict(style, "program");
    let kinds = dict_strs(style_prog, "shape_kinds");
    for kind in [
        "Circle",
        "Ellipse",
        "Rectangle",
        "Polygon",
        "Polyline",
        "Line",
        "Path",
        "Text",
        "Equation",
    ] {
        assert!(
            kinds.iter().any(|k| k == kind),
            "missing kind {kind}: {kinds:?}"
        );
    }
    let canvas = op_dict(style, "canvas");
    assert_eq!(canvas.get("width"), Some(&Attr::float(800.0)));
    assert_eq!(canvas.get("height"), Some(&Attr::float(1200.0)));
    let rules = rule_ops(style);
    assert!(
        rules.len() >= 11,
        "expected shape rules, got {}",
        rules.len()
    );
    let const_ns = attr_dict(
        attr_dict(style_prog, "namespace_assignments").expect("ns"),
        "const",
    )
    .expect("const");
    assert_eq!(dict_str(const_ns, "gh"), Some("200"));
    assert_eq!(dict_str(const_ns, "ch"), Some("canvas.height"));
}

#[test]
fn deterministic_canonical_text_and_bitcode_roundtrip() {
    for src in [
        trio(SET_DOMAIN, SET_SUBSTANCE, SET_STYLE),
        trio(GRAPH_DOMAIN, GRAPH_SUBSTANCE, GRAPH_STYLE),
        trio(SHAPE_DOMAIN, SHAPE_SUBSTANCE, SHAPE_STYLE),
    ] {
        let a = parse_ok(&src);
        let b = parse_ok(&src);
        assert_eq!(a, b, "parse must be deterministic");
        let text = print_generic(&a);
        let parsed = parse_generic(&text).unwrap_or_else(|e| panic!("parse generic failed: {e}"));
        verify_module(&parsed).expect("reparsed generic verifies");
        assert_eq!(print_generic(&parsed), text, "canonical text round-trip");
        let bytes = encode_bitcode(&a).expect("encode bitcode");
        let decoded = decode_bitcode(&bytes).expect("decode bitcode");
        assert_eq!(decoded, a, "bitcode round-trip");
        assert_eq!(semantic_hash(&parsed), semantic_hash(&decoded));
    }
}

#[test]
fn variation_section_and_raw_preservation() {
    let src = format!(
        "--- domain ---\n{domain}\n--- substance ---\n{sub}\n--- style ---\n{style}\n--- variation ---\nname = \"MonsoonCaterpillar95943\"\nseed = 7\n",
        domain = SET_DOMAIN,
        sub = SET_SUBSTANCE,
        style = SET_STYLE
    );
    let module = parse_ok(&src);
    let style = top(&module, "penrose.style");
    let var = op_dict(style, "variation");
    assert_eq!(dict_str(var, "name"), Some("MonsoonCaterpillar95943"));
    assert_eq!(var.get("seed"), Some(&Attr::int(7)));
    let draw = lower_penrose_to_draw(&module).expect("lower");
    verify_module(&draw).expect("draw verifies");
    let scene = &draw.ops[0];
    let meta = op_dict(scene, "metadata");
    assert_eq!(dict_str(meta, "variation"), Some("MonsoonCaterpillar95943"));
    let values = dict_strs(meta, "constraints");
    assert!(values.iter().any(|s| s.contains("contains(")), "{values:?}");
    let obj = dict_strs(meta, "objectives");
    assert!(obj.iter().any(|s| s.contains("norm(")), "{obj:?}");
}

#[test]
fn error_spans_and_bad_bundles() {
    let err = parse_penrose_bundle_to_module("   ").expect_err("empty");
    assert_eq!(err.frontend, "penrose");
    let span = err.span.expect("empty span");
    assert_eq!((span.line, span.column), (1, 1));

    let missing = "--- domain ---\ntype A\n--- substance ---\nA x\n";
    let err = parse_penrose_bundle_to_module(missing).expect_err("missing style");
    assert!(
        err.message.contains("missing required 'style'"),
        "{}",
        err.message
    );

    let unknown =
        "--- domain ---\ntype A\n--- bogus ---\nx\n--- substance ---\nA x\n--- style ---\n";
    let err = parse_penrose_bundle_to_module(unknown).expect_err("unknown section");
    assert!(
        err.message
            .contains("unknown Penrose bundle section 'bogus'"),
        "{}",
        err.message
    );
    let span = err.span.expect("unknown header span");
    assert_eq!(span.line, 3);
    assert_eq!(span.column, 1);

    let dup =
        "--- domain ---\ntype A\n--- domain ---\ntype B\n--- substance ---\nA x\n--- style ---\n";
    let err = parse_penrose_bundle_to_module(dup).expect_err("duplicate");
    assert!(err.message.contains("duplicate"), "{}", err.message);
    assert_eq!(err.span.map(|s| s.line), Some(3));

    let bad_domain = "--- domain ---\ntype\n--- substance ---\nA x\n--- style ---\n";
    let err = parse_penrose_bundle_to_module(bad_domain).expect_err("bad domain");
    assert!(
        err.message.contains("expected type name"),
        "{}",
        err.message
    );
    let span = err.span.expect("domain span");
    assert_eq!(span.line, 2);
    assert_eq!(span.column, 1);

    let bad_substance = "--- domain ---\ntype A\n--- substance ---\nA x\n??? !!\n--- style ---\n";
    let err = parse_penrose_bundle_to_module(bad_substance).expect_err("bad substance");
    assert_eq!(err.span.map(|s| s.line), Some(5), "{}", err.message);

    let bad_style = "--- domain ---\ntype A\n--- substance ---\nA x\n--- style ---\nforall A x {\n  shape x.icon = Circle { }\n";
    let err = parse_penrose_bundle_to_module(bad_style).expect_err("unclosed style block");
    assert!(err.message.contains("unclosed '{'"), "{}", err.message);
    assert_eq!(err.span.map(|s| s.line), Some(6));

    let bad_string = "--- domain ---\ntype A\n--- substance ---\nA x\n--- style ---\ncanvas { width = 100 height = 100 }\nforall A x {\n  shape x.icon = Circle {\n    string: \"oops\n  }\n}\n";
    let err = parse_penrose_bundle_to_module(bad_string).expect_err("bad string");
    assert!(
        err.message.contains("unterminated string literal"),
        "{}",
        err.message
    );
    assert_eq!(err.span.map(|s| s.line), Some(9));

    let bad_canvas = "--- domain ---\ntype A\n--- substance ---\nA x\n--- style ---\ncanvas { width = nope height = 100 }\n";
    let err = parse_penrose_bundle_to_module(bad_canvas).expect_err("bad canvas");
    assert!(err.message.contains("canvas.width"), "{}", err.message);
    assert_eq!(err.span.map(|s| s.line), Some(6));

    let bad_variation = "--- domain ---\ntype A\n--- substance ---\nA x\n--- style ---\ncanvas { width = 100 height = 100 }\n--- variation ---\nseed = nope\n";
    let err = parse_penrose_bundle_to_module(bad_variation).expect_err("bad variation");
    assert!(err.message.contains("seed"), "{}", err.message);
    assert_eq!(err.span.map(|s| s.line), Some(8));

    let malformed_header = "--- domain -\ntype A\n";
    let err = parse_penrose_bundle_to_module(malformed_header).expect_err("malformed header");
    assert!(err.message.contains("malformed"), "{}", err.message);
}

#[test]
fn unsupported_style_construct_strict_and_non_strict() {
    let strict_src = "--- domain ---\ntype A\n--- substance ---\nA x\n--- style ---\ncanvas { width = 100 height = 100 }\ncollect A x into y {\n}\n";
    let err = parse_penrose_bundle_to_module(strict_src).expect_err("collect strict error");
    assert!(err.message.contains("collect"), "{}", err.message);
    let span = err.span.expect("collect span");
    assert_eq!(span.line, 7);
    assert_eq!(span.column, 1);

    let non_strict = parse_penrose_bundle_to_module_with_options(
        strict_src,
        &FrontendOptions {
            deterministic: true,
            strict: false,
        },
    )
    .expect("non-strict parse");
    verify_module(&non_strict).expect("non-strict verifies");
    let style = top(&non_strict, "penrose.style");
    let prog = op_dict(style, "program");
    let unsupported = dict_strs(prog, "unsupported");
    assert!(
        unsupported.iter().any(|s| s.contains("collect")),
        "{unsupported:?}"
    );
    assert!(!dict_strs(prog, "warnings").is_empty());
}

#[test]
fn lowering_emits_verified_drawir_and_svg_for_reference_trios() {
    // Set theory / Euler: 7 circles + 7 equation labels.
    let module = parse_ok(&trio(SET_DOMAIN, SET_SUBSTANCE, SET_STYLE));
    let draw = lower_penrose_to_draw(&module).expect("lower set theory");
    verify_module(&draw).expect("draw verifies");
    assert_eq!(draw.ops.len(), 1);
    let scene = &draw.ops[0];
    assert_eq!(scene.name, "draw.scene");
    let children = &scene.regions[0].ops;
    let shapes: Vec<&Operation> = children.iter().filter(|o| o.name == "draw.shape").collect();
    let texts: Vec<&Operation> = children.iter().filter(|o| o.name == "draw.text").collect();
    assert_eq!(shapes.len(), 7);
    assert_eq!(texts.len(), 7);
    for s in &shapes {
        let geom = op_dict(s, "geometry");
        assert_eq!(dict_str(geom, "shape"), Some("circle"));
    }
    let svg = render_svg_str(&draw).expect("set theory svg");
    assert!(svg.starts_with("<?xml"), "{svg}");
    assert!(svg.contains("draw-scene") && svg.contains("<circle") && svg.contains("<text"));
    assert!(svg.contains(">A<") || svg.contains(">G<"), "{svg}");
    let meta = op_dict(scene, "metadata");
    assert!(!dict_strs(meta, "constraints").is_empty());
    assert!(!dict_strs(meta, "objectives").is_empty());

    // Graph / edges: circles + text + 4 Line shapes.
    let module = parse_ok(&trio(GRAPH_DOMAIN, GRAPH_SUBSTANCE, GRAPH_STYLE));
    let draw = lower_penrose_to_draw(&module).expect("lower graph");
    verify_module(&draw).expect("graph draw verifies");
    let scene = &draw.ops[0];
    let children = &scene.regions[0].ops;
    let mut kind_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut text_count = 0usize;
    for op in children {
        if op.name == "draw.shape" {
            let kind = dict_str(op_dict(op, "geometry"), "shape")
                .unwrap_or("?")
                .to_string();
            *kind_counts.entry(kind).or_default() += 1;
        } else if op.name == "draw.text" {
            text_count += 1;
        }
    }
    assert_eq!(
        kind_counts.get("circle").copied(),
        Some(4),
        "{kind_counts:?}"
    );
    assert_eq!(kind_counts.get("line").copied(), Some(4), "{kind_counts:?}");
    assert_eq!(text_count, 4);
    let svg = render_svg_str(&draw).expect("graph svg");
    assert!(
        svg.contains("<line") && svg.contains("<circle") && svg.contains("<text"),
        "{svg}"
    );
    let meta = op_dict(scene, "metadata");
    assert!(
        dict_strs(meta, "objectives")
            .iter()
            .any(|s| s.contains("shapeDistance") || s.contains("vdist")),
        "{meta:?}"
    );

    // Shapes: every required basic shape kind + Text/Equation draw.text.
    let module = parse_ok(&trio(SHAPE_DOMAIN, SHAPE_SUBSTANCE, SHAPE_STYLE));
    let draw = lower_penrose_to_draw(&module).expect("lower shapes");
    verify_module(&draw).expect("shapes draw verifies");
    let scene = &draw.ops[0];
    let children = &scene.regions[0].ops;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut text_count = 0usize;
    for op in children {
        if op.name == "draw.shape" {
            let kind = dict_str(op_dict(op, "geometry"), "shape")
                .unwrap_or("?")
                .to_string();
            *kinds.entry(kind).or_default() += 1;
        } else if op.name == "draw.text" {
            text_count += 1;
        }
    }
    for required in [
        "circle", "ellipse", "rect", "polygon", "polyline", "line", "path",
    ] {
        assert!(
            kinds.contains_key(required),
            "missing DrawIR shape {required}: {kinds:?}"
        );
    }
    assert!(
        text_count >= 2,
        "expected Text/Equation draw.text ops: {text_count}"
    );
    let svg = render_svg_str(&draw).expect("shapes svg");
    for tag in [
        "<circle",
        "<ellipse",
        "<rect",
        "<polygon",
        "<polyline",
        "<line",
        "<path",
        "<text",
    ] {
        assert!(svg.contains(tag), "SVG missing {tag}\n{svg}");
    }
    // Unsupported reference shape kinds are surfaced in metadata, not faked.
    let meta = op_dict(scene, "metadata");
    let skipped = dict_strs(meta, "unsupported_shape_kinds");
    assert!(
        skipped.iter().any(|k| k == "Image" || k == "Custom"),
        "{skipped:?}"
    );

    // Convenience wrappers.
    let src = trio(SET_DOMAIN, SET_SUBSTANCE, SET_STYLE);
    let set_module = parse_ok(&src);
    let draw2 = parse_penrose_to_draw_module(&src).expect("parse->draw");
    assert_eq!(draw2, draw_two(&src));
    let svg1 = render_penrose_module_svg(&set_module).expect("render module");
    let svg2 = parse_and_render_penrose_svg(&src).expect("parse+render");
    assert_eq!(svg1, svg2);
}

fn draw_two(src: &str) -> Module {
    let m = parse_ok(src);
    lower_penrose_to_draw(&m).expect("lower")
}

#[test]
fn lowering_is_deterministic_and_handles_style_coordinates() {
    let src = trio(SHAPE_DOMAIN, SHAPE_SUBSTANCE, SHAPE_STYLE);
    let m1 = parse_ok(&src);
    let m2 = parse_ok(&src);
    let d1 = lower_penrose_to_draw(&m1).expect("lower1");
    let d2 = lower_penrose_to_draw(&m2).expect("lower2");
    assert_eq!(d1, d2);
    assert_eq!(render_svg_str(&d1).unwrap(), render_svg_str(&d2).unwrap());
    // Static style coordinates from shape-spec.style are evaluated (e.g. the
    // Circle rule computes center = (-cw/6, 2*gh) = (-133.33, 400)).
    let scene = &d1.ops[0];
    let children = &scene.regions[0].ops;
    let circles: Vec<&Operation> = children
        .iter()
        .filter(|op| {
            op.name == "draw.shape" && dict_str(op_dict(op, "geometry"), "shape") == Some("circle")
        })
        .collect();
    assert!(!circles.is_empty());
    let has_expected_x = circles.iter().any(|op| {
        let g = op_dict(op, "geometry");
        matches!(g.get("x"), Some(Attr::Float(x)) if (*x - (-133.333_333_333_333_34 - 50.0)).abs() < 1.0)
    });
    assert!(
        has_expected_x,
        "style coordinate evaluation failed: {circles:?}"
    );
}
