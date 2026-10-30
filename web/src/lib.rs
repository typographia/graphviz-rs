//! graphviz-rs web component (wasm-bindgen).
//!
//! [`convert`] is the product entry point: DOT text in, rendered text out,
//! with the same byte contract the CLI owns — the output string re-encodes
//! (UTF-8) to exactly the bytes `dot` would write for the same input. The
//! rendering itself is the graphviz crate's `gvc` dispatch, so wasm and native
//! share one code path; the unit tests at the bottom run natively against the
//! same [`native_convert`] the binding calls, which is the plan's minimum wasm
//! requirement (compile for `wasm32-unknown-unknown` + native tests over the
//! same function; `wasm-bindgen-test` stays optional).

use wasm_bindgen::prelude::*;

/// Returns the ported Graphviz version.
#[wasm_bindgen]
pub fn version() -> String {
    graphviz::VERSION.to_string()
}

/// The output formats `convert` accepts, each pinning its engine the way the
/// CLI job would (`gvLayoutJobs` + `gvRender`).
fn parse_format(format: &str) -> Option<(graphviz::gvc::Engine, graphviz::gvc::Format)> {
    use graphviz::gvc::{Engine, Format};
    match format {
        "canon" => Some((Engine::Dot, Format::Canon)),
        "dot" | "gv" => Some((Engine::Dot, Format::Dot)),
        "svg-nop" | "svg-nop1" => Some((Engine::Nop1, Format::Svg)),
        "svg-nop2" => Some((Engine::Nop2, Format::Svg)),
        "plain" => Some((Engine::Nop1, Format::Plain)),
        _ => None,
    }
}

/// The wasm entry point: `convert(text, format)` renders `text` in `format`
/// (`canon`, `dot`, `gv`, `svg-nop`/`svg-nop1`, `svg-nop2`, `plain`).
///
/// Errors carry C's diagnostic text (`Error: <stdin>: …` for a parse error,
/// the layout failure's two-line form for a missing position, the M0 boundary
/// message for a nop2 edge-pos reuse under `-Tplain`) instead of C's
/// partial-output-plus-exit-1: the JS caller gets either the bytes or the
/// reason, never a silent half page. Within that form the `chkPort`
/// `Warning: node …, port … unrecognized` lines the CLI prints on this path
/// are dropped — they are warnings, not the failure reason, and the JS error
/// carries the reason; the CLI remains the diagnostics-exact surface.
/// (The brief sketched the error side as `JsString`; with `wasm-bindgen`
/// alone that type lives in `js-sys`, and the zero-new-deps constraint keeps
/// it out — `JsValue` from a Rust `String` is the same rejected JS string on
/// the other side of the boundary. Note the error text is the Latin-1-decoded
/// message, so a JS consumer re-encodes it as UTF-8 — byte `E9` becomes
/// `C3 A9` — and lone JS surrogates are replaced with U+FFFD by the JS→wasm
/// string transfer before this code sees them; inherent to the JS-string
/// boundary, unlike the success path which re-encodes to the CLI's exact
/// bytes.)
#[wasm_bindgen]
pub fn convert(text: &str, format: &str) -> Result<String, JsValue> {
    native_convert(text, format).map_err(|e| JsValue::from_str(&e))
}

/// [`convert`] without the wasm types — the function the native unit tests
/// exercise, byte-for-byte identical to what the binding returns.
pub fn native_convert(text: &str, format: &str) -> Result<String, String> {
    use graphviz::cgraph::parser::parse_stream_named_with_warnings;
    use graphviz::gvc::{Job, LayoutFailure};

    let Some((engine, format)) = parse_format(format) else {
        return Err(format!(
            "Format: \"{format}\" not recognized. Use one of: canon dot gv plain svg-nop svg-nop1 svg-nop2"
        ));
    };

    // P13: the CLI reads bytes and projects one Latin-1 char per byte, and the
    // renderers' width tables count characters of that projection — a JS
    // string arrives as UTF-8, so the same projection is what keeps wasm
    // output byte-compatible with the CLI's.
    let projected: String = text.bytes().map(|b| b as char).collect();

    let mut rendered: Option<Vec<u8>> = None;
    let mut rest = projected.as_str();
    loop {
        let mut warnings = Vec::new();
        let stream =
            // `Error: <stdin>: {msg}` — e.msg only, as the CLI prints it
            // (aagerror's message already carries the line; no Display suffix)
            parse_stream_named_with_warnings(rest, Some("<stdin>"), &mut warnings)
                .map_err(|e| format!("Error: <stdin>: {}\n", e.msg))?;
        let Some(graph) = stream.graph else {
            break;
        };
        let mut g = graph;
        let job = Job {
            engine,
            format,
            diagnostics: Default::default(),
            // the wasm `convert` surface carries no CLI flags: C's Y_invert
            // global defaults to false
            y_invert: false,
        };
        if let Err(e) = job.layout(&mut g) {
            match e {
                // the nop failure still renders in C (partial output, exit 1);
                // the wasm contract reports it instead
                LayoutFailure::Nop { .. }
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

/// The layout failure as text, mirroring the CLI's stderr lines.
fn layout_error_text(e: &graphviz::gvc::LayoutFailure) -> String {
    match e {
        graphviz::gvc::LayoutFailure::Nop {
            bad_pos,
            port_warnings: _,
            no_pos,
            pre: _,
        } => {
            let mut text = String::new();
            for (node, pos) in bad_pos {
                text.push_str(&format!(
                    "Error: node {node}, position {pos}, expected two doubles\n"
                ));
            }
            // `port_warnings` (the CLI's `Warning: node …, port …` lines) are
            // deliberately not part of the error text — see the convert docs
            if let Some((node, graph)) = no_pos {
                text.push_str(&format!(
                    "Error: node {node} in graph {graph} has no position\n\
                     as required by the -n flag\n"
                ));
            }
            text
        }
        graphviz::gvc::LayoutFailure::Unimplemented(engine) => format!(
            "Error: layout engine \"{engine}\" is not implemented in this build \
             (implemented: circo, dot, fdp, neato, nop, nop1, nop2, osage, \
             patchwork, sfdp, twopi)\n"
        ),
        // same P24 message the CLI prints (RULEBOOK §0.5)
        graphviz::gvc::LayoutFailure::UnimplementedFeature { feature, anchor } => {
            format!("Error: {feature} is not implemented in this build ({anchor})\n")
        }
        // same ABORT-class message the CLI prints (DEV-009); the literal
        // carries its own trailing newline (agerror.c:86-125 prints the
        // buffer verbatim; mincross.c:1726), so none is appended here
        graphviz::gvc::LayoutFailure::Aborted { message, anchor: _ } => {
            format!("Error: {message}")
        }
    }
}

// ---------------------------------------------------------------------------
// native tests over the same code path
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::native_convert;

    const TRIANGLE: &str = "digraph{a [pos=\"0,0\"] b [pos=\"100,100\"] a -> b}";

    #[test]
    fn canon_matches_the_cli_contract() {
        // parse → write: the canonical form of the graph
        let out = native_convert("digraph{a->b}", "canon").expect("convert");
        assert_eq!(out, "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n");
    }

    #[test]
    fn dot_and_gv_render_the_attached_form() {
        // T7a: -Tdot runs the layout and attaches the geometry (bb, pos,
        // height/width) before writing — C's FORMAT_DOT hook — so the bytes
        // are the attached form, not the canonical one.  gv shares the dot
        // core byte-for-byte (gvrender_core_dot.c:470-472).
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
        // the nop1 SVG of the triangle, byte-for-byte what the CLI emits —
        // start-to-end anchors pin the document without restating all bytes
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
        // nop2 shares the layout here (no edge pos to reuse)
        let out2 = native_convert(TRIANGLE, "svg-nop2").expect("convert");
        assert_eq!(out, out2);
    }

    #[test]
    fn plain_is_the_reference_plain_document() {
        let out = native_convert(TRIANGLE, "plain").expect("convert");
        // byte-identical to the reference build's -Knop1 -Tplain for the
        // same input (oracle-probed)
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
        // a UTF-8 label: the projection gives the model one char per byte and
        // the output re-encodes to the same bytes — the identical bytes the
        // CLI writes for the same input file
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
        // the byte contract: the string re-encodes to the CLI's stderr bytes
        // empty input renders nothing (C: exit 0, no output)
        assert_eq!(native_convert("", "canon").unwrap(), "");
    }

    #[test]
    fn layout_failures_report_instead_of_partial_output() {
        let err = native_convert("digraph{a}", "svg-nop").unwrap_err();
        assert_eq!(
            err,
            "Error: node a in graph %1 has no position\nas required by the -n flag\n"
        );
        // a real engine is the M0 boundary
        assert!(native_convert("digraph{a [pos=\"0,0\"]}", "plain").is_ok());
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
