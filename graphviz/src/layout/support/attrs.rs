//! Shared late attribute accessors for layout engines.
use crate::cgraph::model::{AttrCat, Graph};

fn parse_late_double(raw: Option<&str>, dflt: f64, min: f64) -> f64 {
    match raw {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// Late edge double attribute: only edge attributes declared in the graph
/// attribute schema are looked up; unset/empty/non-numeric values fall back
/// to `dflt`, numeric values are clamped to `min`.
pub(crate) fn late_double_edge(g: &Graph, e: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    parse_late_double(g.edges[e].attrs.get(name), dflt, min)
}

/// Graph-scoped late double attribute; `declared` distinguishes an explicit
/// schema declaration from an undeclared attribute name.
#[cfg_attr(
    not(any(feature = "layout-circo", feature = "layout-patchwork")),
    allow(dead_code, reason = "used by circo and patchwork layout features")
)]
pub(crate) fn late_double_graph_declared(
    g: &Graph,
    path: &[usize],
    name: &str,
    declared: bool,
    dflt: f64,
    min: f64,
) -> f64 {
    if !declared {
        return dflt;
    }
    parse_late_double(g.attr(path, AttrCat::Graph, name), dflt, min)
}

/// Graph-scoped late double attribute, checking the graph schema itself.
pub(crate) fn late_double_graph_at(
    g: &Graph,
    path: &[usize],
    name: &str,
    dflt: f64,
    min: f64,
) -> f64 {
    if g.attr_def(path, AttrCat::Graph, name).is_none() {
        return dflt;
    }
    parse_late_double(g.attr(path, AttrCat::Graph, name), dflt, min)
}

/// Root graph late double attribute.
pub(crate) fn late_double_graph(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    late_double_graph_at(g, &[], name, dflt, min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::model::AttrCat;

    fn graph() -> Graph {
        let mut g = crate::cgraph::parser::parse_dot(
            "digraph G { a -> b [penwidth=2.5, labelangle=-999]; }",
        )
        .expect("parse dot");
        g.declare_attr(&[], AttrCat::Edge, "penwidth");
        g.declare_attr(&[], AttrCat::Edge, "labelangle");
        g.declare_attr(&[], AttrCat::Edge, "weight");
        g.declare_attr(&[], AttrCat::Graph, "ranksep");
        g
    }

    #[test]
    fn late_double_edge_declared_values_clamp_and_default() {
        let g = graph();
        assert_eq!(late_double_edge(&g, 0, "penwidth", 1.0, 0.0), 2.5);
        assert_eq!(late_double_edge(&g, 0, "labelangle", -25.0, -180.0), -180.0);
        assert_eq!(late_double_edge(&g, 0, "weight", 7.0, 0.0), 7.0);
        assert_eq!(late_double_edge(&g, 0, "undeclared", 7.0, 0.0), 7.0);
    }

    #[test]
    fn late_double_graph_respects_declaration_and_bounds() {
        let mut g = graph();
        assert_eq!(late_double_graph(&g, "ranksep", 0.5, 0.1), 0.5);
        g.set_attr(&[], AttrCat::Graph, "ranksep", "0.01");
        assert_eq!(late_double_graph(&g, "ranksep", 0.5, 0.1), 0.1);
        g.set_attr(&[], AttrCat::Graph, "ranksep", "bad");
        assert_eq!(late_double_graph(&g, "ranksep", 0.5, 0.1), 0.5);
        assert_eq!(
            late_double_graph_declared(&g, &[], "ranksep", false, 9.0, 0.0),
            9.0
        );
    }
}
