//! graphviz-rs web component (wasm-bindgen).
use std::fmt::Write;
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
pub fn version() -> String {
    graphviz::VERSION.to_string()
}
fn parse_format(format: &str) -> Option<(graphviz::gvc::Engine, graphviz::gvc::Format)> {
    use graphviz::gvc::{Engine, Format};
    match format {
        "canon" => Some((Engine::Dot, Format::Canon)),
        "dot" | "gv" => Some((Engine::Dot, Format::Dot)),
        "svg-nop" | "svg-nop1" => Some((Engine::Nop1, Format::Svg)),
        "svg-nop2" => Some((Engine::Nop2, Format::Svg)),
        "plain" => Some((Engine::Nop1, Format::Plain)),
        "svg" | "svg-dot" => Some((Engine::Dot, Format::Svg)),
        _ => None,
    }
}
#[wasm_bindgen]
pub fn convert(text: &str, format: &str) -> Result<String, JsValue> {
    native_convert(text, format).map_err(|e| JsValue::from_str(&e))
}
pub fn native_convert(text: &str, format: &str) -> Result<String, String> {
    native_convert_with_options(text, format, false)
}
pub fn native_convert_with_options(
    text: &str,
    format: &str,
    subgraph_layouts: bool,
) -> Result<String, String> {
    use graphviz::cgraph::parser::parse_stream_named_with_warnings_opts;
    use graphviz::gvc::{Job, LayoutFailure};
    let Some((engine, format)) = parse_format(format) else {
        return Err(format!(
            "Format: \"{format}\" not recognized. Use one of: canon dot gv plain svg svg-dot svg-nop svg-nop1 svg-nop2"
        ));
    };
    let projected: String = text.bytes().map(|b| b as char).collect();
    let mut rendered: Option<Vec<u8>> = None;
    let mut rest = projected.as_str();
    loop {
        let mut warnings = Vec::new();
        let stream = parse_stream_named_with_warnings_opts(
            rest,
            Some("<stdin>"),
            &mut warnings,
            subgraph_layouts,
        )
        .map_err(|e| format!("Error: <stdin>: {}\n", e.msg))?;
        let Some(graph) = stream.graph else {
            break;
        };
        let mut g = graph;
        let job = Job {
            engine,
            format,
            diagnostics: Default::default(),
            y_invert: false,
            subgraph_layouts,
        };
        if let Err(e) = job.layout(&mut g) {
            match e {
                LayoutFailure::Nop(_)
                | LayoutFailure::Unimplemented(_)
                | LayoutFailure::UnimplementedFeature { .. }
                | LayoutFailure::Aborted { .. } => {
                    return Err(layout_error_text(&e));
                }
            }
        }
        let mut out = Vec::new();
        job.render(&mut g, &mut out)
            .map_err(|e| format!("Error: {e}\n"))?;
        rendered
            .get_or_insert_with(Vec::new)
            .extend_from_slice(&out);
        if stream.resume == 0 || stream.resume >= rest.len() {
            break;
        }
        rest = &rest[stream.resume..];
    }
    let bytes = rendered.unwrap_or_default();
    String::from_utf8(bytes)
        .map_err(|_| "output is not valid UTF-8 (the input contained lone surrogates?)".to_owned())
}
fn layout_error_text(e: &graphviz::gvc::LayoutFailure) -> String {
    match e {
        graphviz::gvc::LayoutFailure::Nop(nop) => {
            let mut text = String::new();
            for (node, pos) in &nop.bad_pos {
                let _ = writeln!(
                    text,
                    "Error: node {node}, position {pos}, expected two doubles"
                );
            }
            if let Some((node, graph)) = &nop.no_pos {
                let _ = writeln!(
                    text,
                    "Error: node {node} in graph {graph} has no position\n\
                     as required by the -n flag"
                );
            }
            text
        }
        graphviz::gvc::LayoutFailure::Unimplemented(engine) => format!(
            "Error: layout engine \"{engine}\" is not implemented in this build \
             (implemented: circo, dot, fdp, neato, nop, nop1, nop2, osage, \
             patchwork, sfdp, twopi)\n"
        ),
        graphviz::gvc::LayoutFailure::UnimplementedFeature { feature, anchor } => {
            format!("Error: {feature} is not implemented in this build ({anchor})\n")
        }
        graphviz::gvc::LayoutFailure::Aborted { message, anchor: _ } => {
            format!("Error: {message}")
        }
    }
}
/// Stateful WebAssembly Graphviz instance.  The caller must explicitly declare
/// whether optional per-subgraph layout engine selection is enabled when
/// constructing the instance.
#[wasm_bindgen]
pub struct Graphviz {
    subgraph_layouts: bool,
}
#[wasm_bindgen]
impl Graphviz {
    #[wasm_bindgen(constructor)]
    pub fn new(subgraph_layouts: bool) -> Graphviz {
        Graphviz { subgraph_layouts }
    }
    pub fn version(&self) -> String {
        version()
    }
    pub fn convert(&self, text: &str, format: &str) -> Result<String, JsValue> {
        native_convert_with_options(text, format, self.subgraph_layouts)
            .map_err(|e| JsValue::from_str(&e))
    }
}
#[cfg(test)]
mod tests {
    use super::{Graphviz, native_convert, native_convert_with_options};
    const TRIANGLE: &str = "digraph{a [pos=\"0,0\"] b [pos=\"100,100\"] a -> b}";
    #[test]
    fn canon_matches_the_cli_contract() {
        let out = native_convert("digraph{a->b}", "canon").expect("convert");
        assert_eq!(out, "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n");
    }
    #[test]
    fn dot_and_gv_render_the_attached_form() {
        let dot = native_convert("digraph{a->b}", "dot").expect("convert");
        assert!(
            dot.contains("graph [bb="),
            "-Tdot carries the placed bb: {dot}"
        );
        assert!(dot.contains("pos="), "-Tdot carries pos: {dot}");
        assert_ne!(dot, native_convert("digraph{a->b}", "canon").unwrap());
        assert_eq!(native_convert("digraph{a->b}", "gv").unwrap(), dot);
    }
    #[test]
    fn svg_nop_is_the_reference_document() {
        let out = native_convert(TRIANGLE, "svg-nop").expect("convert");
        assert!(
            out.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n"),
            "{out}"
        );
        assert!(out.contains("<!-- Generated by graphviz version "), "{out}");
        assert!(out.contains("<g id=\"node1\" class=\"node\">"), "{out}");
        assert!(
            out.contains("<path fill=\"none\" stroke=\"black\" d=\"M"),
            "{out}"
        );
        assert!(out.trim_end().ends_with("</svg>"), "{out}");
        let out2 = native_convert(TRIANGLE, "svg-nop2").expect("convert");
        assert_eq!(out, out2);
    }
    #[test]
    fn plain_is_the_reference_plain_document() {
        let out = native_convert(TRIANGLE, "plain").expect("convert");
        assert_eq!(
            out,
            concat!(
                "graph 1 2.1389 1.8889\n",
                "node a 0.375 0.25 0.75 0.5 a solid ellipse black lightgrey\n",
                "node b 1.7639 1.6389 0.75 0.5 b solid ellipse black lightgrey\n",
                "edge a b 4 0.58594 0.46094 0.81232 0.68732 1.1748 1.0498 1.4379 1.3129 solid black\n",
                "stop\n"
            )
        );
    }
    #[test]
    fn multi_byte_input_round_trips_through_the_byte_projection() {
        let out = native_convert(
            "digraph{a [pos=\"0,0\" label=\"中文节点\"] b [pos=\"100,100\"]}",
            "svg-nop",
        )
        .expect("convert");
        assert!(out.contains("中文节点"), "{out}");
    }
    #[test]
    fn parse_errors_report_c_text() {
        let err = native_convert("digraph { a -> }", "canon").unwrap_err();
        assert_eq!(err, "Error: <stdin>: syntax error in line 1 near '}'\n");
        assert_eq!(native_convert("", "canon").unwrap(), "");
    }
    #[test]
    fn layout_failures_report_instead_of_partial_output() {
        let err = native_convert("digraph{a}", "svg-nop").unwrap_err();
        assert_eq!(
            err,
            "Error: node a in graph %1 has no position\nas required by the -n flag\n"
        );
        assert!(native_convert("digraph{a [pos=\"0,0\"]}", "plain").is_ok());
    }
    #[test]
    fn subgraph_layouts_require_explicit_instance_flag() {
        let src = "digraph G { layout=dot; subgraph cluster_a { layout=neato; a; b; c; a->b; b->c; } x -> a; }";
        let enabled = native_convert_with_options(src, "svg", true).expect("enabled");
        let disabled = native_convert_with_options(src, "svg", false).expect("disabled");
        assert!(enabled.contains("<svg"), "{enabled}");
        assert_ne!(enabled, disabled, "enabled must run the subgraph engine");
        let _ = Graphviz::new(true);
    }
    #[test]
    fn unknown_formats_are_rejected_loudly() {
        let err = native_convert("digraph{}", "png").unwrap_err();
        assert!(err.contains("not recognized"), "{err}");
        for format in [
            "canon", "dot", "gv", "svg-nop", "svg-nop1", "svg-nop2", "plain",
        ] {
            assert!(native_convert("digraph{}", format).is_ok(), "{format}");
        }
    }
}
