//! `cmd/tools/ccomps.c` — connected-component decomposition of DOT graphs.
//!
//! The CLI mirrors upstream ccomps' option surface (`-s -x -X -C -e -n -v -o -z`)
//! while reusing graphviz-rs' cgraph parser/writer and the component analysis
//! helpers in `layout::support::ccomps`.
use graphviz::cgraph::model::{AttrList, EdgeSlot, Graph, NodeId};
use graphviz::cgraph::parser::{ErrorKind, parse_stream_named_with_warnings};
use graphviz::cgraph::write::agwrite;
use graphviz::layout::support::ccomps::cccomps;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage: ccomps [-svenCx?] [-X[#%]s[-f]] [-o<out template>] <files>
  -s - silent
  -x - external
  -X - extract component
  -C - use clusters
  -e - do not induce edges
  -n - do not induce subgraphs
  -v - verbose
  -o - output file template
  -z - sort by size, largest first
  -? - print usage
If no files are specified, stdin is used
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrintMode {
    Internal,
    External,
    Extract,
    Silent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum XMode {
    None,
    ByIndex,
    BySize,
}

#[derive(Clone)]
struct Component {
    members: Vec<NodeId>,
    edges: Vec<usize>,
}

struct Opts {
    print_mode: PrintMode,
    use_clusters: bool,
    do_edges: bool,
    do_all: bool,
    verbose: bool,
    sorted: bool,
    sort_index: i32,
    sort_final: i32,
    x_mode: XMode,
    x_index: i32,
    x_final: i32,
    x_node: Option<String>,
    outfile: Option<String>,
    files: Vec<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            print_mode: PrintMode::Internal,
            use_clusters: false,
            do_edges: true,
            do_all: true,
            verbose: false,
            sorted: false,
            sort_index: 0,
            sort_final: 0,
            x_mode: XMode::None,
            x_index: -1,
            x_final: -1,
            x_node: None,
            outfile: None,
            files: Vec::new(),
        }
    }
}

fn usage(code: i32) -> ! {
    print!("{USAGE}");
    let _ = io::stdout().flush();
    std::process::exit(code);
}

#[cold]
fn missing_arg(opt: char) {
    eprintln!("ccomps: option -{opt} missing argument - ignored");
}

#[cold]
fn unrecognized(opt: char) -> ! {
    eprintln!("ccomps: option -{opt} unrecognized");
    usage(1);
}

#[cold]
fn extract_number_error(arg: &str) {
    eprintln!("ccomps: number expected in -X{arg} flag - ignored");
}

#[cold]
fn extract_range_error(final_index: i32, start_index: i32, arg: &str) {
    eprintln!(
        "ccomps: final index {final_index} < start index {start_index} in -X{arg} flag - ignored"
    );
}

fn parse_unsigned_prefix(s: &str) -> Option<(usize, &str)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let value = s[..digits].parse::<usize>().ok()?;
    Some((value, &s[digits..]))
}

fn apply_extract(opts: &mut Opts, arg: &str, by_size: bool) {
    let Some((index, rest)) = parse_unsigned_prefix(arg) else {
        extract_number_error(arg);
        return;
    };
    opts.x_mode = if by_size {
        XMode::BySize
    } else {
        XMode::ByIndex
    };
    opts.x_index = index.min(i32::MAX as usize) as i32;
    opts.print_mode = PrintMode::Extract;
    if let Some(after_dash) = rest.strip_prefix('-') {
        if let Some((final_index, _)) = parse_unsigned_prefix(after_dash) {
            let final_index = final_index.min(i32::MAX as usize) as i32;
            opts.x_final = final_index;
            if final_index < opts.x_index {
                opts.print_mode = PrintMode::Internal;
                extract_range_error(final_index, opts.x_index, arg);
            }
        } else if !after_dash.is_empty() {
            opts.print_mode = PrintMode::Internal;
            extract_number_error(arg);
        } else {
            opts.x_final = -1;
        }
    } else {
        opts.x_final = opts.x_index;
    }
}

fn apply_x(opts: &mut Opts, arg: &str) {
    if let Some(rest) = arg.strip_prefix('#') {
        apply_extract(opts, rest, false);
    } else if let Some(rest) = arg.strip_prefix('%') {
        apply_extract(opts, rest, true);
    } else {
        opts.x_node = Some(arg.to_string());
        opts.print_mode = PrintMode::Extract;
    }
}

fn parse_args(argv: &[String]) -> Opts {
    let mut opts = Opts::default();
    let mut raw_files: Vec<String> = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < argv.len() {
        let arg = &argv[i];
        if end_opts || arg == "-" || !arg.starts_with('-') {
            raw_files.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        let bytes = arg.as_bytes();
        let mut j = 1usize;
        while j < bytes.len() {
            let c = bytes[j] as char;
            match c {
                's' => opts.print_mode = PrintMode::Silent,
                'x' => opts.print_mode = PrintMode::External,
                'C' => opts.use_clusters = true,
                'e' => opts.do_edges = false,
                'n' => opts.do_all = false,
                'v' => opts.verbose = true,
                'z' => opts.sorted = true,
                '?' => usage(0),
                'o' | 'X' => {
                    let value = if j + 1 < bytes.len() {
                        arg[j + 1..].to_string()
                    } else if i + 1 < argv.len() {
                        i += 1;
                        argv[i].clone()
                    } else {
                        missing_arg(c);
                        j = bytes.len();
                        continue;
                    };
                    if c == 'o' {
                        opts.outfile = Some(value);
                    } else {
                        apply_x(&mut opts, &value);
                    }
                    j = bytes.len();
                    continue;
                }
                _ => unrecognized(c),
            }
            j += 1;
        }
        i += 1;
    }
    opts.files = raw_files;
    if opts.sorted {
        if opts.print_mode == PrintMode::Extract && opts.x_index >= 0 {
            opts.print_mode = PrintMode::Internal;
            opts.sort_index = opts.x_index;
            opts.sort_final = opts.x_final;
        } else if opts.print_mode == PrintMode::External {
            opts.sort_index = -1;
            opts.print_mode = PrintMode::Internal;
        } else {
            opts.sorted = false;
        }
    }
    opts
}

struct Output {
    template: Option<String>,
    root: String,
    suffix: String,
    count: usize,
}

impl Output {
    fn new(template: Option<String>) -> Self {
        let (root, suffix) = match &template {
            Some(path) => match path.rfind('.') {
                Some(dot) => (path[..dot].to_string(), path[dot + 1..].to_string()),
                None => (path.clone(), String::new()),
            },
            None => (String::new(), String::new()),
        };
        Self {
            template,
            root,
            suffix,
            count: 0,
        }
    }

    fn discards(&self) -> bool {
        self.template.as_deref() == Some("/dev/null")
    }

    fn next_name(&self) -> Option<String> {
        let template = self.template.as_ref()?;
        if self.count == 0 {
            Some(template.clone())
        } else if self.suffix.is_empty() {
            Some(format!("{}_{}", self.root, self.count))
        } else {
            Some(format!("{}_{}.{}", self.root, self.count, self.suffix))
        }
    }

    fn write_graph(&mut self, g: &Graph) -> Result<(), ()> {
        if let Some(name) = self.next_name() {
            let file = File::create(&name).map_err(|err| {
                open_output_error(&name, &err);
            })?;
            let mut out = BufWriter::new(file);
            if agwrite(g, &mut out).is_err() || out.flush().is_err() {
                return Err(());
            }
        } else {
            let stdout = io::stdout();
            let mut out = BufWriter::new(stdout.lock());
            if agwrite(g, &mut out).is_err() || out.flush().is_err() {
                return Err(());
            }
        }
        self.count += 1;
        Ok(())
    }
}

#[cold]
fn open_output_error(name: &str, err: &io::Error) {
    eprintln!("Could not open {name} for writing");
    eprintln!("ccomps: {err}");
}

#[cold]
fn input_error(name: &str, err: &io::Error) {
    eprintln!("ccomps: can't open {name}: {err}");
}

#[cold]
fn syntax_error(name: &str, msg: &str) {
    eprintln!("ccomps: {name}: {msg}");
}

#[cold]
fn warning_message(msg: &str) {
    eprintln!("Warning: {msg}");
}

#[cold]
fn component_not_found(index: i32, graph_name: &str) {
    eprintln!("ccomps: component {index} not found in graph {graph_name} - ignored");
}

#[cold]
fn node_not_found(node: &str, graph_name: &str) {
    eprintln!("ccomps: node {node} not found in graph {graph_name} - ignored");
}

#[cold]
fn verbose_component(index: usize, nodes: usize, edges: usize) {
    eprintln!("({index:4}) {nodes:7} nodes {edges:7} edges");
}

#[cold]
fn verbose_total(nodes: usize, edges: usize, components: usize, graph_name: &str) {
    eprintln!("       {nodes:7} nodes {edges:7} edges {components:7} components {graph_name}");
}

#[cold]
fn component_name(graph_name: &str, index: usize) -> String {
    format!("{graph_name}_cc_{index}")
}

#[cold]
fn extract_name(graph_name: &str) -> String {
    format!("{graph_name}_cc")
}

fn copy_attr_list(dst: &mut AttrList, src: &AttrList) {
    for def in src.iter() {
        if def.html {
            dst.set_html(&def.name, &def.defval);
        } else {
            dst.set(&def.name, &def.defval);
        }
    }
}

fn copy_graph_attrs(dst: &mut Graph, src: &Graph) {
    copy_attr_list(&mut dst.attrs.graph, &src.attrs.graph);
    copy_attr_list(&mut dst.attrs.node, &src.attrs.node);
    copy_attr_list(&mut dst.attrs.edge, &src.attrs.edge);
    copy_attr_list(&mut dst.attrs.own, &src.attrs.own);
}

fn copy_subgraph_attrs(dst: &mut Graph, path: &[usize], src: &Graph) {
    let sub = dst.subgraph_mut(path);
    copy_attr_list(&mut sub.attrs.graph, &src.attrs.graph);
    copy_attr_list(&mut sub.attrs.node, &src.attrs.node);
    copy_attr_list(&mut sub.attrs.edge, &src.attrs.edge);
    copy_attr_list(&mut sub.attrs.own, &src.attrs.own);
}

fn is_cluster(g: &Graph, path: &[usize]) -> bool {
    let sub = g.subgraph(path);
    if sub.name().to_ascii_lowercase().starts_with("cluster") {
        return true;
    }
    sub.attrs
        .own
        .get("cluster")
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "yes" | "1"))
}

fn edge_attrs_copy(dst: &mut Graph, tail: NodeId, head: NodeId, key: Option<&str>, src: &AttrList) {
    if let Some(idx) = dst.find_edge(&[], tail, head, key) {
        copy_attr_list(&mut dst.edges[idx].attrs, src);
    }
}

fn add_edge_with_attrs(
    dst: &mut Graph,
    path: &[usize],
    tail: NodeId,
    head: NodeId,
    key: Option<&str>,
    src: &AttrList,
) {
    match dst.add_edge(path, tail, head, key) {
        EdgeSlot::New(_) | EdgeSlot::Existing(_) => {
            edge_attrs_copy(dst, tail, head, key, src);
        }
        EdgeSlot::Refused => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn project_subgraphs(
    dst: &mut Graph,
    dst_parent: &[usize],
    src: &Graph,
    src_parent: &[usize],
    map: &[Option<NodeId>],
    member: &[bool],
    opts: &Opts,
    in_cluster: bool,
) {
    let children = src.subgraph(src_parent).subgraphs.len();
    for i in 0..children {
        let mut src_path = src_parent.to_vec();
        src_path.push(i);
        let has_members = src
            .iter_local_nodes(&src_path)
            .any(|(id, _)| member.get(id).copied().unwrap_or(false));
        if !has_members && !in_cluster {
            continue;
        }
        let name = src.subgraph(&src_path).name();
        let sub_idx = dst.open_subgraph(dst_parent, Some(&name));
        let mut dst_path = dst_parent.to_vec();
        dst_path.push(sub_idx);
        copy_subgraph_attrs(dst, &dst_path, src.subgraph(&src_path));
        if has_members {
            for (id, _) in src.iter_local_nodes(&src_path) {
                if member.get(id).copied().unwrap_or(false)
                    && let Some(new_id) = map.get(id).and_then(|v| *v)
                {
                    dst.install_node(&dst_path, new_id);
                }
            }
        }
        if opts.do_edges {
            for e in &src.subgraph(&src_path).edges {
                if member.get(e.tail).copied().unwrap_or(false)
                    && member.get(e.head).copied().unwrap_or(false)
                    && let (Some(&tail), Some(&head)) = (
                        map.get(e.tail).and_then(|v| v.as_ref()),
                        map.get(e.head).and_then(|v| v.as_ref()),
                    )
                {
                    let key = e.is_named().then_some(e.key.as_str());
                    add_edge_with_attrs(dst, &dst_path, tail, head, key, &e.attrs);
                }
            }
        }
        let child_in_cluster = in_cluster || (opts.use_clusters && is_cluster(src, &src_path));
        project_subgraphs(
            dst,
            &dst_path,
            src,
            &src_path,
            map,
            member,
            opts,
            child_in_cluster,
        );
    }
}

fn node_members(g: &Graph, members: &[NodeId]) -> Vec<bool> {
    let mut present = vec![false; g.n_nodes()];
    for &id in members {
        if id < present.len() {
            present[id] = true;
        }
    }
    present
}

fn populate_component(
    dst: &mut Graph,
    dst_path: &[usize],
    src: &Graph,
    comp: &Component,
    opts: &Opts,
) -> Vec<Option<NodeId>> {
    let mut map = vec![None; src.n_nodes()];
    let mut ordered = comp.members.clone();
    graphviz::common::sort::sort(&mut ordered);
    ordered.dedup();
    let member = node_members(src, &ordered);
    for &old_id in &ordered {
        if old_id >= src.n_nodes() {
            continue;
        }
        let node = src.node(old_id);
        let new_id = dst.add_node_html(dst_path, src.node_name(old_id), src.node_html(old_id));
        copy_attr_list(&mut dst.node_mut(new_id).attrs, &node.attrs);
        if old_id < map.len() {
            map[old_id] = Some(new_id);
        }
    }
    if opts.do_edges {
        for &ei in &comp.edges {
            let Some(e) = src.edges.get(ei) else {
                continue;
            };
            let (Some(&tail), Some(&head)) = (
                map.get(e.tail).and_then(|v| v.as_ref()),
                map.get(e.head).and_then(|v| v.as_ref()),
            ) else {
                continue;
            };
            let key = e.is_named().then_some(e.key.as_str());
            add_edge_with_attrs(dst, dst_path, tail, head, key, &e.attrs);
        }
    }
    if opts.do_all {
        project_subgraphs(dst, dst_path, src, &[], &map, &member, opts, false);
    }
    map
}

fn connected_components(g: &Graph) -> Vec<Component> {
    let n = g.n_nodes();
    let mut adj: Vec<Vec<NodeId>> = vec![Vec::new(); n];
    for e in &g.edges {
        if e.tail < n && e.head < n {
            adj[e.tail].push(e.head);
            if e.tail != e.head {
                adj[e.head].push(e.tail);
            }
        }
    }
    let order: Vec<NodeId> = g.iter_live_nodes().map_collect(|(id, _)| id);
    let mut seen = vec![false; n];
    let mut comps: Vec<Component> = Vec::new();
    let mut comp_id = vec![usize::MAX; n];
    for start in order {
        if start >= n || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut members = Vec::new();
        while let Some(v) = stack.pop() {
            members.push(v);
            for &other in &adj[v] {
                if other < n && !seen[other] {
                    seen[other] = true;
                    stack.push(other);
                }
            }
        }
        graphviz::common::sort::sort(&mut members);
        let cid = comps.len();
        for &id in &members {
            comp_id[id] = cid;
        }
        comps.push(Component {
            members,
            edges: Vec::new(),
        });
    }
    for (ei, e) in g.edges.iter().enumerate() {
        if e.tail >= n || e.head >= n {
            continue;
        }
        let cid = comp_id[e.tail];
        if cid != usize::MAX && comp_id[e.head] == cid {
            comps[cid].edges.push(ei);
        }
    }
    comps
}

fn cluster_components(g: &Graph) -> Vec<Component> {
    let mut warnings = Vec::new();
    let members_list: Vec<Vec<NodeId>> = {
        let mut warn = |text: String| warnings.push(text);
        cccomps(g, &mut warn).into_iter().map_collect(|c| {
            let mut members = c.members;
            graphviz::common::sort::sort(&mut members);
            members.dedup();
            members
        })
    };
    for text in &warnings {
        warning_message(text);
    }
    let n = g.n_nodes();
    let mut comp_id = vec![usize::MAX; n];
    let mut comps: Vec<Component> = Vec::with_capacity(members_list.len());
    for members in members_list {
        let cid = comps.len();
        for &id in &members {
            if id < n {
                comp_id[id] = cid;
            }
        }
        comps.push(Component {
            members,
            edges: Vec::new(),
        });
    }
    for (ei, e) in g.edges.iter().enumerate() {
        if e.tail >= n || e.head >= n {
            continue;
        }
        let cid = comp_id[e.tail];
        if cid != usize::MAX && comp_id[e.head] == cid {
            comps[cid].edges.push(ei);
        }
    }
    comps
}

fn make_component_graph(src: &Graph, name: &str, comp: &Component, opts: &Opts) -> Graph {
    let mut out = Graph::new(src.kind(), name, src.strict());
    copy_graph_attrs(&mut out, src);
    populate_component(&mut out, &[], src, comp, opts);
    out
}

fn build_internal_graph(src: &Graph, graph_name: &str, comps: &[Component], opts: &Opts) -> Graph {
    let mut out = Graph::new(src.kind(), &src.name(), src.strict());
    copy_graph_attrs(&mut out, src);
    for (i, comp) in comps.iter().enumerate() {
        let name = component_name(graph_name, i);
        let sub_idx = out.append_subgraph(&[], &name);
        let path = vec![sub_idx];
        populate_component(&mut out, &path, src, comp, opts);
    }
    out
}

fn component_edge_count(comp: &Component, do_edges: bool) -> usize {
    if do_edges { comp.edges.len() } else { 0 }
}

fn find_node_by_name(g: &Graph, name: &str) -> Option<NodeId> {
    g.iter_live_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .map(|(id, _)| id)
}

fn write_selected_component(
    src: &Graph,
    comp: &Component,
    opts: &Opts,
    output: &mut Output,
    name: &str,
) -> Result<(), ()> {
    if output.discards() {
        return Ok(());
    }
    let out = make_component_graph(src, name, comp, opts);
    output.write_graph(&out)
}

fn process_graph(
    g: &Graph,
    opts: &Opts,
    output: &mut Output,
    total_nodes: &mut usize,
    total_edges: &mut usize,
) -> Result<i32, ()> {
    let graph_name = if g.name().starts_with('%') {
        format!("_{}", g.name())
    } else {
        g.name().to_string()
    };
    if let Some(node_name) = &opts.x_node {
        let Some(node_id) = find_node_by_name(g, node_name) else {
            node_not_found(node_name, &g.name());
            return Ok(1);
        };
        let comps = if opts.use_clusters {
            cluster_components(g)
        } else {
            connected_components(g)
        };
        let selected = comps
            .iter()
            .find(|comp| comp.members.contains(&node_id))
            .cloned()
            .unwrap_or_else(|| Component {
                members: vec![node_id],
                edges: Vec::new(),
            });
        let name = extract_name(&graph_name);
        if opts.print_mode != PrintMode::Silent {
            write_selected_component(g, &selected, opts, output, &name)?;
        }
        if opts.verbose {
            verbose_component(
                0,
                selected.members.len(),
                component_edge_count(&selected, opts.do_edges),
            );
        }
        return Ok(0);
    }

    let comps = if opts.use_clusters {
        cluster_components(g)
    } else {
        connected_components(g)
    };
    let c_cnt = comps.len();
    *total_nodes += g.iter_live_nodes().count();
    *total_edges += g.edges.len();

    if opts.sorted {
        let mut order: Vec<usize> = (0..c_cnt).collect_vec();
        graphviz::common::sort::sort_by(&mut order, &mut |&a, &b| {
            comps[b].members.len().cmp(&comps[a].members.len())
        });
        let mut selected: Vec<usize> = Vec::new();
        if opts.sort_index < 0 {
            selected.extend(order.iter().copied());
        } else if opts.x_mode == XMode::ByIndex {
            let start = opts.sort_index as usize;
            if start >= order.len() {
                component_not_found(opts.sort_index, &g.name());
            } else {
                let end = if opts.sort_final >= opts.sort_index {
                    (opts.sort_final as usize).min(order.len().saturating_sub(1))
                } else {
                    order.len().saturating_sub(1)
                };
                selected.extend(order[start..=end].iter().copied());
            }
        } else if opts.x_mode == XMode::BySize {
            let max_size = if opts.sort_final == -1 {
                order.first().map_or(0, |&i| comps[i].members.len() as i32)
            } else {
                opts.sort_final
            };
            for &orig_idx in &order {
                let size = comps[orig_idx].members.len() as i32;
                if size > max_size {
                    continue;
                }
                if size < opts.sort_index {
                    break;
                }
                selected.push(orig_idx);
            }
        } else {
            selected.extend(order.iter().copied());
        }
        if opts.print_mode != PrintMode::Silent {
            for &orig_idx in &selected {
                let name = component_name(&graph_name, orig_idx);
                write_selected_component(g, &comps[orig_idx], opts, output, &name)?;
            }
        }
        if opts.verbose {
            verbose_total(*total_nodes, *total_edges, c_cnt, &g.name());
        }
        return Ok((c_cnt > 1) as i32);
    }

    if opts.print_mode == PrintMode::Internal {
        if !output.discards() {
            let out = build_internal_graph(g, &graph_name, &comps, opts);
            output.write_graph(&out)?;
        }
        if opts.verbose {
            verbose_total(*total_nodes, *total_edges, c_cnt, &g.name());
        }
        return Ok((c_cnt > 1) as i32);
    }

    let mut extracted = false;
    for (i, comp) in comps.iter().enumerate() {
        let name = component_name(&graph_name, i);
        let size = comp.members.len();
        let mut should_write = false;
        let mut early_return = false;
        match opts.print_mode {
            PrintMode::External => should_write = true,
            PrintMode::Extract => {
                if opts.x_mode == XMode::ByIndex {
                    if opts.x_index < 0 || opts.x_index <= i as i32 {
                        extracted = true;
                        should_write = true;
                        if opts.x_final >= 0 && opts.x_final == i as i32 {
                            early_return = true;
                        }
                    }
                } else if opts.x_mode == XMode::BySize
                    && opts.x_index <= size as i32
                    && (opts.x_final == -1 || size as i32 <= opts.x_final)
                {
                    extracted = true;
                    should_write = true;
                }
            }
            PrintMode::Internal | PrintMode::Silent => {}
        }
        if should_write && opts.print_mode != PrintMode::Silent {
            write_selected_component(g, comp, opts, output, &name)?;
        }
        if opts.verbose {
            verbose_component(i, size, component_edge_count(comp, opts.do_edges));
        }
        if early_return {
            return Ok(0);
        }
    }
    if opts.print_mode == PrintMode::Extract && !extracted && opts.x_mode == XMode::ByIndex {
        component_not_found(opts.x_index, &g.name());
        return Ok(1);
    }
    if opts.verbose {
        verbose_total(*total_nodes, *total_edges, c_cnt, &g.name());
    }
    Ok((c_cnt > 1) as i32)
}

fn process_text(text: &str, file_name: Option<&str>, opts: &Opts, output: &mut Output) -> i32 {
    let mut rest = text;
    let mut rc = 0i32;
    loop {
        let mut warnings = Vec::new();
        let parsed = parse_stream_named_with_warnings(rest, file_name, &mut warnings);
        for w in &warnings {
            warning_message(w);
        }
        let stream = match parsed {
            Ok(s) => s,
            Err(e) => {
                if e.kind == ErrorKind::Syntax {
                    syntax_error(file_name.unwrap_or("<stdin>"), &e.msg);
                    rc += 1;
                }
                break;
            }
        };
        let Some(graph) = stream.graph else {
            break;
        };
        rest = &rest[stream.resume..];
        let mut total_nodes = 0usize;
        let mut total_edges = 0usize;
        match process_graph(&graph, opts, output, &mut total_nodes, &mut total_edges) {
            Ok(v) => rc += v,
            Err(()) => return 1,
        }
    }
    rc
}

fn read_stdin() -> Result<String, io::Error> {
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes)?;
    Ok(bytes.iter().map_collect_string(|&b| b as char))
}

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().collect_vec();
    let opts = parse_args(&argv[1..]);
    let mut output = Output::new(opts.outfile.clone());
    let mut rc = 0i32;
    if opts.files.is_empty() {
        match read_stdin() {
            Ok(text) => rc = process_text(&text, None, &opts, &mut output),
            Err(err) => {
                input_error("<stdin>", &err);
                return ExitCode::from(1);
            }
        }
    } else {
        for name in &opts.files {
            match fs::read(name) {
                Ok(bytes) => {
                    let text: String = bytes.iter().map_collect_string(|&b| b as char);
                    rc += process_text(&text, Some(name), &opts, &mut output);
                }
                Err(err) => {
                    input_error(name, &err);
                    rc += 1;
                }
            }
        }
    }
    ExitCode::from((rc & 0xff) as u8)
}
use graphviz::common::iter::IteratorExt as _;
