//! `gvplugin_graph` (gvplugin.c:487-801): the graph `-P` renders instead of
//! the command line's inputs.
//!
//! The registry is fixed for a build, so the package/api/typestr table is
//! generated from the pinned build's plugin sources
//! (`registry.rs`; see the header there).  The construction order is the C
//! function's own, which matters twice: the canon writer walks nodes in
//! creation order, and the layout engines see that order too.

use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, NodeId};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Api {
    Render,
    Layout,
    TextLayout,
    Device,
    LoadImage,
}

mod registry;

/// `api_names[]` (gvcext.h:26): the order the builder loops in.
const API_ORDER: [Api; 5] = [
    Api::Render,
    Api::Layout,
    Api::TextLayout,
    Api::Device,
    Api::LoadImage,
];

/// The type half of a typestr ("svg:svg" -> "svg"), the list's sort key.
fn plugin_type(ts: &str) -> &str {
    match ts.split_once(':') {
        Some((q, _)) => q,
        None => ts,
    }
}

fn api_name(api: Api) -> &'static str {
    match api {
        Api::Render => "render",
        Api::Layout => "layout",
        Api::TextLayout => "textlayout",
        Api::Device => "device",
        Api::LoadImage => "loadimage",
    }
}

fn set_node(g: &mut Graph, id: NodeId, name: &str, val: &str) {
    g.node_mut(id).attrs.set(name, val);
}

/// `agedge` with the invis style the builder always applies to these edges.
fn invis_edge(g: &mut Graph, path: &[usize], tail: NodeId, head: NodeId) {
    if let EdgeSlot::New(i) | EdgeSlot::Existing(i) = g.add_edge(path, tail, head, None) {
        // the index is into the graph at `path`, not the root
        g.set_edge_attr(path, i, "style", "invis");
    }
}

/// The alias hacks (gvplugin.c:553-570, 726-742): `(node name, label)`.
fn alias(q: &str) -> (&str, &str) {
    if q.starts_with("jp") {
        ("jpg", "jpeg\\njpe\\njpg")
    } else if q.starts_with("tif") {
        ("tif", "tiff\\ntif")
    } else if q == "x11" || q == "xlib" {
        ("x11", "x11\\nxlib")
    } else if q == "dot" || q == "gv" {
        ("gv", "gv\\ndot")
    } else {
        (q, q)
    }
}

/// `gvplugin_graph` (gvplugin.c:487-801).
pub(crate) fn plugin_graph() -> Graph {
    let mut g = Graph::new(GraphKind::Digraph, "G", false);
    // agattr_text declarations, in the order the writer prints them
    for name in ["label", "rankdir", "rank", "ranksep"] {
        g.declare_attr(&[], AttrCat::Graph, name);
    }
    // the node label default is NODENAME_ESC (a non-empty default, so it
    // prints); the other three are declared empty and stay off the header
    g.set_attr(&[], AttrCat::Node, "label", "\\N");
    for name in ["shape", "style", "width"] {
        g.declare_attr(&[], AttrCat::Node, name);
    }
    g.declare_attr(&[], AttrCat::Edge, "style");
    g.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    g.set_attr(&[], AttrCat::Graph, "ranksep", "2.5");
    g.set_attr(&[], AttrCat::Graph, "label", "Plugins");

    let mut name_buf = String::new();
    for (pkg, apis) in registry::PACKAGES {
        name_buf.clear();
        let _ = write!(name_buf, "cluster_{pkg}");
        let sg = g.open_subgraph(&[], Some(&name_buf));
        let sg_path = vec![sg];
        g.set_attr(&sg_path, AttrCat::Graph, "label", pkg);

        let mut loadimage_n: Option<NodeId> = None;
        let mut renderer_n: Option<NodeId> = None;
        let mut device_n: Option<NodeId> = None;
        let mut textlayout_n: Option<NodeId> = None;
        let mut layout_n: Option<NodeId> = None;
        let mut neededge_loadimage = false;
        let mut neededge_device = false;

        for api in API_ORDER {
            name_buf.clear();
            let _ = write!(name_buf, "{pkg}_{}", api_name(api));
            let ssg = g.open_subgraph(&sg_path, Some(&name_buf));
            let ssg_path = vec![sg, ssg];
            g.set_attr(&ssg_path, AttrCat::Graph, "rank", "same");

            // gvplugin.c:69-99: the available list is alpha sorted by type
            // (the part before ':'), and duplicates of one type are inserted
            // AHEAD of the older ones — so equal types run newest-first.
            let mut keyed: Vec<(usize, &str)> = apis
                .iter()
                .filter(|(a, _)| *a == api)
                .flat_map(|(_, t)| t.iter().copied())
                .enumerate()
                .collect();
            keyed.sort_by(|a, b| plugin_type(a.1).cmp(plugin_type(b.1)).then(b.0.cmp(&a.0)));
            let typestrs: Vec<&str> = keyed.into_iter().map(|(_, t)| t).collect();

            for ts in &typestrs {
                let (q0, _p) = match ts.split_once(':') {
                    Some((q, p)) => (q, p),
                    None => (*ts, ""),
                };
                match api {
                    Api::Device => {
                        let (q, lq) = alias(q0);
                        name_buf.clear();
                        let _ = write!(name_buf, "{pkg}_device_{q}");
                        let n = g.add_node(&ssg_path, &name_buf);
                        set_node(&mut g, n, "label", lq);
                        set_node(&mut g, n, "width", "1.0");
                        set_node(&mut g, n, "shape", "box");
                        device_n = Some(n);
                        // `if (!(p && *p))`: a device without a renderer part
                        // hangs off a shared `render_cg` node.  No typestr in
                        // the pinned build reaches this arm.
                    }
                    Api::LoadImage => {
                        let (q, lq) = alias(q0);
                        name_buf.clear();
                        let _ = write!(name_buf, "{pkg}_loadimage_{q}");
                        let n = g.add_node(&ssg_path, &name_buf);
                        set_node(&mut g, n, "label", lq);
                        set_node(&mut g, n, "width", "1.0");
                        set_node(&mut g, n, "shape", "box");
                        loadimage_n = Some(n);
                    }
                    Api::Render => {
                        name_buf.clear();
                        let _ = write!(name_buf, "render_{q0}");
                        let n = g.add_node(&ssg_path, &name_buf);
                        set_node(&mut g, n, "label", q0);
                        renderer_n = Some(n);
                    }
                    Api::TextLayout => {
                        name_buf.clear();
                        let _ = write!(name_buf, "textlayout_{q0}");
                        let n = g.add_node(&ssg_path, &name_buf);
                        set_node(&mut g, n, "shape", "invtriangle");
                        set_node(&mut g, n, "label", "T");
                        textlayout_n = Some(n);
                    }
                    Api::Layout => {
                        name_buf.clear();
                        let _ = write!(name_buf, "layout_{q0}");
                        let n = g.add_node(&ssg_path, &name_buf);
                        set_node(&mut g, n, "shape", "hexagon");
                        set_node(&mut g, n, "label", q0);
                        layout_n = Some(n);
                    }
                }
            }

            // the per-api invisible placeholders (gvplugin.c:612-670)
            if api == Api::LoadImage && loadimage_n.is_none() {
                neededge_loadimage = true;
                name_buf.clear();
                let _ = write!(name_buf, "{pkg}_loadimage_invis");
                let n = g.add_node(&ssg_path, &name_buf);
                set_node(&mut g, n, "style", "invis");
                set_node(&mut g, n, "label", "");
                set_node(&mut g, n, "width", "1.0");
                loadimage_n = Some(n);

                name_buf.clear();
                let _ = write!(name_buf, "{pkg}_loadimage_invis_src");
                let src = g.add_node(&[], &name_buf);
                set_node(&mut g, src, "style", "invis");
                set_node(&mut g, src, "label", "");
                invis_edge(&mut g, &[], src, n);
            }
            if api == Api::Render && renderer_n.is_none() {
                neededge_loadimage = true;
                neededge_device = true;
                name_buf.clear();
                let _ = write!(name_buf, "{pkg}_render_invis");
                let n = g.add_node(&ssg_path, &name_buf);
                set_node(&mut g, n, "style", "invis");
                set_node(&mut g, n, "label", "");
                renderer_n = Some(n);
            }
            if api == Api::Device && device_n.is_none() {
                neededge_device = true;
                name_buf.clear();
                let _ = write!(name_buf, "{pkg}_device_invis");
                let n = g.add_node(&ssg_path, &name_buf);
                set_node(&mut g, n, "style", "invis");
                set_node(&mut g, n, "label", "");
                set_node(&mut g, n, "width", "1.0");
                device_n = Some(n);
            }
        }

        // the package-level chains (gvplugin.c:671-698)
        if neededge_loadimage
            && let (Some(l), Some(r)) = (loadimage_n, renderer_n)
        {
            invis_edge(&mut g, &sg_path, l, r);
        }
        if neededge_device
            && let (Some(r), Some(d)) = (renderer_n, device_n)
        {
            invis_edge(&mut g, &sg_path, r, d);
        }
        if let (Some(l), Some(t)) = (loadimage_n, textlayout_n) {
            invis_edge(&mut g, &sg_path, l, t);
        }
        if let (Some(l), Some(lay)) = (loadimage_n, layout_n) {
            invis_edge(&mut g, &sg_path, l, lay);
        }
    }

    // the output_formats pass (gvplugin.c:700-799)
    let of = g.open_subgraph(&[], Some("output_formats"));
    let of_path = vec![of];
    g.set_attr(&of_path, AttrCat::Graph, "rank", "same");
    for (pkg, apis) in registry::PACKAGES {
        for api in API_ORDER {
            // gvplugin.c:69-99: the available list is alpha sorted by type
            // (the part before ':'), and duplicates of one type are inserted
            // AHEAD of the older ones — so equal types run newest-first.
            let mut keyed: Vec<(usize, &str)> = apis
                .iter()
                .filter(|(a, _)| *a == api)
                .flat_map(|(_, t)| t.iter().copied())
                .enumerate()
                .collect();
            keyed.sort_by(|a, b| plugin_type(a.1).cmp(plugin_type(b.1)).then(b.0.cmp(&a.0)));
            let typestrs: Vec<&str> = keyed.into_iter().map(|(_, t)| t).collect();
            for ts in &typestrs {
                let (q0, p) = match ts.split_once(':') {
                    Some((q, p)) => (q, p),
                    None => (*ts, ""),
                };
                let (q, lq) = alias(q0);
                match api {
                    Api::Device => {
                        name_buf.clear();
                        let _ = write!(name_buf, "{pkg}_device_{q}");
                        let n = g.add_node(&[], &name_buf);
                        name_buf.clear();
                        let _ = write!(name_buf, "output_{q}");
                        let m = match g.lookup_node(&of_path, &name_buf) {
                            Some(id) => id,
                            None => {
                                let id = g.add_node(&of_path, &name_buf);
                                set_node(&mut g, id, "label", lq);
                                set_node(&mut g, id, "shape", "note");
                                id
                            }
                        };
                        if g.find_edge(&[], n, m, None).is_none() {
                            g.add_edge(&[], n, m, None);
                        }
                        if !p.is_empty() {
                            name_buf.clear();
                            let _ = write!(name_buf, "render_{p}");
                            let r = g.add_node(&[], &name_buf);
                            if g.find_edge(&[], r, n, None).is_none() {
                                g.add_edge(&[], r, n, None);
                            }
                        }
                    }
                    Api::LoadImage => {
                        name_buf.clear();
                        let _ = write!(name_buf, "{pkg}_loadimage_{q}");
                        let n = g.add_node(&[], &name_buf);
                        name_buf.clear();
                        let _ = write!(name_buf, "input_{q}");
                        let m = match g.lookup_node(&[], &name_buf) {
                            Some(id) => id,
                            None => {
                                let id = g.add_node(&[], &name_buf);
                                set_node(&mut g, id, "label", lq);
                                set_node(&mut g, id, "shape", "note");
                                id
                            }
                        };
                        if g.find_edge(&[], m, n, None).is_none() {
                            g.add_edge(&[], m, n, None);
                        }
                        if !p.is_empty() {
                            name_buf.clear();
                            let _ = write!(name_buf, "render_{p}");
                            let r = g.add_node(&[], &name_buf);
                            if g.find_edge(&[], n, r, None).is_none() {
                                g.add_edge(&[], n, r, None);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    g
}
