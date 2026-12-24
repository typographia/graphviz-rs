//! `cmd/tools/gvgen.c` + `cmd/tools/graph_generator.c` — generate graphs.
use graphviz::common::rng::GlibcRand;
use std::env;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "Usage: %s [-dv?] [options]
 -c<n>         : cycle 
 -C<x,y>       : cylinder 
 -g[f]<h,w>    : grid (folded if f is used)
 -G[f]<h,w>    : partial grid (folded if f is used)
 -h<x>         : hypercube 
 -k<x>         : complete 
 -b<x,y>       : complete bipartite
 -B<x,y>       : ball
 -i<n>         : generate <n> random
 -m<x>         : triangular mesh
 -M<x,y>       : x by y Moebius strip
 -n<prefix>    : use <prefix> in node names (\"\")
 -N<name>      : use <name> for the graph (\"\")
 -o<outfile>   : put output in <outfile> (stdout)
 -p<x>         : path 
 -r<x>,<n>     : random graph
 -R<n>         : random rooted tree on <n> vertices
 -s<x>         : star
 -S<x>         : 2D sierpinski
 -S<x>,<d>     : <d>D sierpinski (<d> = 2,3)
 -t<x>         : binary tree
 -t<x>,<n>     : n-ary tree
 -T<x,y>       : torus
 -T<x,y,t1,t2> : twisted torus
 -u<seed>      : state for random number generation
 -w<x>         : wheel
 -d            : directed graph
 -v            : verbose mode
 -?            : print usage
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum GraphType {
    Unknown,
    Grid,
    Circle,
    Complete,
    CompleteB,
    Path,
    Tree,
    Torus,
    Cylinder,
    Mobius,
    RandomG,
    RandomT,
    Ball,
    Sierpinski,
    Hypercube,
    Star,
    Wheel,
    TriMesh,
}

#[derive(Default)]
struct Opts {
    graph_size1: u32,
    graph_size2: u32,
    cnt: u32,
    parm1: u32,
    parm2: u32,
    verbose: bool,
    is_partial: bool,
    fold_val: i32,
    directed: bool,
    outfile: Option<String>,
    pfx: String,
    name: String,
    seed: u32,
}

fn usage(cmd: &str, to_stderr: bool) -> ! {
    let text = USAGE.replacen("%s", cmd, 1);
    if to_stderr {
        eprint!("{text}");
        std::process::exit(1);
    }
    print!("{text}");
    std::process::exit(0);
}

fn read_pos<'a>(_cmd: &str, s: &'a str, need_rest: bool) -> Option<(u32, &'a str)> {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < b.len() && b[i] == b'+' {
        i += 1;
    }
    let digits = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits {
        eprintln!("ill-formed integer \"{s}\" ");
        return None;
    }
    let text = &s[start..i];
    let val = match text.parse::<u64>() {
        Ok(v) if v <= u32::MAX as u64 && v >= 1 => v as u32,
        Ok(v) if v == 0 => {
            eprintln!("integer \"{s}\" less than 1");
            return None;
        }
        _ => {
            eprintln!("ill-formed integer \"{s}\" ");
            return None;
        }
    };
    let rest = &s[i..];
    if need_rest {
        Some((val, rest))
    } else {
        if !rest.is_empty() {
            // C's readOne ignores the first strtoul end pointer? It passes NULL,
            // meaning trailing text is not validated by readPos itself.
        }
        Some((val, rest))
    }
}

fn set_one(cmd: &str, s: &str, opts: &mut Opts) -> bool {
    match read_pos(cmd, s, false) {
        Some((v, _)) => {
            opts.graph_size1 = v;
            true
        }
        None => false,
    }
}

fn set_two(cmd: &str, s: &str, opts: &mut Opts) -> bool {
    let Some((d, rest)) = read_pos(cmd, s, true) else {
        return false;
    };
    opts.graph_size1 = d;
    if !rest.starts_with(',') {
        eprintln!("ill-formed int pair \"{s}\" ");
        return false;
    }
    let Some((d2, _)) = read_pos(cmd, &rest[1..], false) else {
        return false;
    };
    if d2 > 1 {
        opts.graph_size2 = d2;
        true
    } else {
        false
    }
}

fn set_two_two_opt(cmd: &str, s: &str, opts: &mut Opts, dflt: u32) -> bool {
    let Some((d, rest)) = read_pos(cmd, s, true) else {
        return false;
    };
    opts.graph_size1 = d;
    if !rest.starts_with(',') {
        eprintln!("ill-formed int pair \"{s}\" ");
        return false;
    }
    let Some((d2, rest2)) = read_pos(cmd, &rest[1..], true) else {
        return false;
    };
    if d2 == 0 {
        return true;
    }
    opts.graph_size2 = d2;
    if !rest2.starts_with(',') {
        opts.parm1 = dflt;
        opts.parm2 = dflt;
        return true;
    }
    let Some((p1, rest3)) = read_pos(cmd, &rest2[1..], true) else {
        return false;
    };
    if p1 == 0 {
        return false;
    }
    opts.parm1 = p1;
    if !rest3.starts_with(',') {
        opts.parm2 = dflt;
        return true;
    }
    let Some((p2, _)) = read_pos(cmd, &rest3[1..], false) else {
        return false;
    };
    opts.parm2 = p2;
    true
}

fn set_two_opt(cmd: &str, s: &str, opts: &mut Opts, dflt: u32) -> bool {
    let Some((d, rest)) = read_pos(cmd, s, true) else {
        return false;
    };
    opts.graph_size1 = d;
    if !rest.starts_with(',') {
        opts.graph_size2 = dflt;
        return true;
    }
    let Some((d2, _)) = read_pos(cmd, &rest[1..], false) else {
        return false;
    };
    if d2 > 1 {
        opts.graph_size2 = d2;
        true
    } else {
        false
    }
}

fn errexit(cmd: &str, opt: char) -> ! {
    eprintln!("in flag -{opt}");
    usage(cmd, true);
}

struct Rng {
    inner: GlibcRand,
}

impl Rng {
    fn new(seed: u32) -> Self {
        Rng {
            inner: GlibcRand::new(seed),
        }
    }
    fn rand(&mut self) -> i32 {
        self.inner.rand()
    }
    fn random_small(&mut self, bound: i32) -> i32 {
        const RAND_MAX: i32 = 2147483647;
        let discard_threshold = RAND_MAX - ((RAND_MAX as u32 + 1) % bound as u32) as i32;
        loop {
            let r = self.inner.rand();
            if r <= discard_threshold {
                return r % bound;
            }
        }
    }
    fn random_u64(&mut self, bound: u64) -> u64 {
        let discard_threshold = u64::MAX - (u64::MAX - bound + 1) % bound;
        loop {
            let mut r = 0u64;
            let mut i = 0u32;
            while i < 8 {
                let byte = self.random_small(256) as u8;
                r |= (byte as u64) << (i * 8);
                i += 1;
            }
            if r <= discard_threshold {
                return r % bound;
            }
        }
    }
}

struct Emitter<W: Write> {
    out: W,
    directed: bool,
    pfx: String,
    pending: Vec<(u32, u32)>,
}

const ISOLATED_NODE_KEY: &str = "_gvgen_isolated_node";

impl<W: Write> Emitter<W> {
    fn edge(&mut self, t: u32, h: u32) {
        self.pending.push((t, h));
    }
    fn flush(&mut self) -> io::Result<()> {
        use drawing_ir::diagram_chunk::{DiagramChunkBuilder, DiagramChunkError, GraphRecord};
        if self.pending.is_empty() {
            return Ok(());
        }
        let mut labels: Vec<u32> = Vec::with_capacity(self.pending.len() * 2);
        for &(t, h) in &self.pending {
            labels.push(t);
            if h > 0 {
                labels.push(h);
            }
        }
        labels.sort_unstable();
        labels.dedup();
        let mut rows = std::collections::BTreeMap::new();
        let mut builder = DiagramChunkBuilder::new();
        let map_err = |err: DiagramChunkError| io::Error::other(err.to_string());
        for (row, &label) in labels.iter().enumerate() {
            let name = format!("{}{}", self.pfx, label);
            builder
                .push_node_with(&name, false, |_| Ok(()))
                .map_err(map_err)?;
            rows.insert(label, row as u32);
        }
        let edge_start = builder.edge_rows();
        for &(t, h) in &self.pending {
            let tail = *rows
                .get(&t)
                .ok_or_else(|| io::Error::other(format!("gvgen emitter lost node {t}")))?;
            let (head, key) = if h == 0 {
                (tail, ISOLATED_NODE_KEY)
            } else {
                (
                    *rows
                        .get(&h)
                        .ok_or_else(|| io::Error::other(format!("gvgen emitter lost node {h}")))?,
                    "",
                )
            };
            builder
                .push_edge_with(tail, head, key, |_| Ok(()))
                .map_err(map_err)?;
        }
        let edge_count = builder.edge_rows() - edge_start;
        let mut tables = [0u32; 4];
        for table in &mut tables {
            *table = builder.add_attr_table_with(|_| Ok(())).map_err(map_err)?;
        }
        builder
            .push_graph(&GraphRecord {
                parent: None,
                kind: u8::from(!self.directed),
                name: "G",
                name_html: false,
                strict: false,
                seq: 0,
                anon_seq: 0,
                graph_seq: 0,
                graph_attrs: tables[0],
                node_attrs: tables[1],
                edge_attrs: tables[2],
                own_attrs: tables[3],
                event_start: 0,
                event_count: 0,
                cmd_start: 0,
                cmd_count: 0,
                dict_start: 0,
                dict_count: 0,
                edge_start,
                edge_count,
            })
            .map_err(map_err)?;
        let chunk = builder.finish().map_err(map_err)?;
        graphviz::ir_path::note_diagram_chunk_read();
        let graph = chunk.graph(0).map_err(map_err)?;
        for index in 0..graph.edge_count {
            let edge = chunk.edge(graph.edge_start + index).map_err(map_err)?;
            let tail = chunk.node(edge.tail).map_err(map_err)?.name;
            if edge.key == ISOLATED_NODE_KEY {
                writeln!(self.out, "  {tail}")?;
            } else {
                let head = chunk.node(edge.head).map_err(map_err)?.name;
                if self.directed {
                    writeln!(self.out, "  {tail} -> {head}")?;
                } else {
                    writeln!(self.out, "  {tail} -- {head}")?;
                }
            }
        }
        self.pending.clear();
        graphviz::ir_path::note_graph_ir_projection();
        graphviz::ir_path::note_diagram_chunk_direct();
        Ok(())
    }
    fn close_open(&mut self) {
        let _ = self.flush();
        let _ = if self.directed {
            writeln!(self.out, "}}\ndigraph {{")
        } else {
            writeln!(self.out, "}}\ngraph {{")
        };
    }
}

fn make_path(n: u32, ef: &mut dyn FnMut(u32, u32)) {
    if n == 1 {
        ef(1, 0);
        return;
    }
    let mut i = 2u32;
    while i <= n {
        ef(i - 1, i);
        i += 1;
    }
}

fn make_complete(n: u32, ef: &mut dyn FnMut(u32, u32)) {
    if n == 1 {
        ef(1, 0);
        return;
    }
    let mut i = 1u32;
    while i < n {
        let mut j = i + 1;
        while j <= n {
            ef(i, j);
            j += 1;
        }
        i += 1;
    }
}

fn make_circle(n: u32, ef: &mut dyn FnMut(u32, u32)) {
    if n < 3 {
        eprintln!("Warning: degenerate circle of {n} vertices");
        make_path(n, ef);
        return;
    }
    let mut i = 1u32;
    while i < n {
        ef(i, i + 1);
        i += 1;
    }
    ef(1, n);
}

fn make_star(n: u32, ef: &mut dyn FnMut(u32, u32)) {
    if n < 3 {
        eprintln!("Warning: degenerate star of {n} vertices");
        make_path(n, ef);
        return;
    }
    let mut i = 2u32;
    while i <= n {
        ef(1, i);
        i += 1;
    }
}

fn make_wheel(n: u32, ef: &mut dyn FnMut(u32, u32)) {
    if n < 4 {
        eprintln!("Warning: degenerate wheel of {n} vertices");
        make_complete(n, ef);
        return;
    }
    make_star(n, ef);
    let mut i = 2u32;
    while i < n {
        ef(i, i + 1);
        i += 1;
    }
    ef(2, n);
}

fn make_complete_b(dim1: u32, dim2: u32, ef: &mut dyn FnMut(u32, u32)) {
    let mut i = 1u32;
    while i <= dim1 {
        let mut j = 1u32;
        while j <= dim2 {
            ef(i, dim1 + j);
            j += 1;
        }
        i += 1;
    }
}

fn make_torus(dim1: u32, dim2: u32, ef: &mut dyn FnMut(u32, u32)) {
    let mut n = 0u32;
    let mut i = 1u32;
    while i <= dim1 {
        let mut j = 1u32;
        while j < dim2 {
            ef(n + j, n + j + 1);
            j += 1;
        }
        ef(n + 1, n + dim2);
        n += dim2;
        i += 1;
    }
    let mut i = 1u32;
    while i <= dim2 {
        let mut j = 1u32;
        while j < dim1 {
            ef(dim2 * (j - 1) + i, dim2 * j + i);
            j += 1;
        }
        ef(i, dim2 * (dim1 - 1) + i);
        i += 1;
    }
}

fn make_twisted_torus(dim1: u32, dim2: u32, t1: u32, t2: u32, ef: &mut dyn FnMut(u32, u32)) {
    let mut i = 0u32;
    while i < dim1 {
        let mut j = 0u32;
        while j < dim2 {
            let li = (i + t1) % dim1;
            let lj = (j + 1) % dim2;
            ef(i + j * dim1 + 1, li + lj * dim1 + 1);
            let li = (i + 1) % dim1;
            let lj = (j + t2) % dim2;
            ef(i + j * dim1 + 1, li + lj * dim1 + 1);
            j += 1;
        }
        i += 1;
    }
}

fn make_cylinder(dim1: u32, dim2: u32, ef: &mut dyn FnMut(u32, u32)) {
    let mut n = 0u32;
    let mut i = 1u32;
    while i <= dim1 {
        let mut j = 1u32;
        while j < dim2 {
            ef(n + j, n + j + 1);
            j += 1;
        }
        ef(n + 1, n + dim2);
        n += dim2;
        i += 1;
    }
    let mut i = 1u32;
    while i <= dim2 {
        let mut j = 1u32;
        while j < dim1 {
            ef(dim2 * (j - 1) + i, dim2 * j + i);
            j += 1;
        }
        i += 1;
    }
}

fn make_square_grid(
    dim1: u32,
    dim2: u32,
    connect_corners: i32,
    partial: bool,
    ef: &mut dyn FnMut(u32, u32),
) {
    let mut i = 0u32;
    while i < dim1 {
        let mut j = 0u32;
        while j < dim2 {
            let tl = i * dim2 + j + 1;
            if j + 1 < dim2
                && (!partial
                    || j < 2 * dim2 / 6
                    || j >= 4 * dim2 / 6
                    || i <= 2 * dim1 / 6
                    || i > 4 * dim1 / 6)
            {
                ef(tl, i * dim2 + j + 2);
            }
            if i + 1 < dim1 {
                ef(tl, (i + 1) * dim2 + j + 1);
            }
            let oute = |h: u32, ef: &mut dyn FnMut(u32, u32)| {
                if tl < h {
                    ef(tl, h);
                }
            };
            if connect_corners == 1 {
                if i == 0 && j == 0 {
                    oute((dim1 - 1) * dim2 + dim2, ef);
                } else if i + 1 == dim1 && j == 0 {
                    oute(dim2, ef);
                } else if i == 0 && j + 1 == dim2 {
                    oute((dim1 - 1) * dim2 + 1, ef);
                } else if i + 1 == dim1 && j + 1 == dim2 {
                    oute(1, ef);
                }
            } else if connect_corners == 2 {
                if i == 0 && j == 0 {
                    oute(dim2, ef);
                } else if i + 1 == dim1 && j == 0 {
                    oute((dim1 - 1) * dim2 + dim2, ef);
                } else if i == 0 && j + 1 == dim2 {
                    oute(1, ef);
                } else if i + 1 == dim1 && j + 1 == dim2 {
                    oute((dim1 - 1) * dim2 + 1, ef);
                }
            }
            j += 1;
        }
        i += 1;
    }
}

fn make_tree(depth: u32, nary: u32, ef: &mut dyn FnMut(u32, u32)) {
    let n = ((nary as f64).powf(depth as f64) - 1.0) / (nary as f64 - 1.0);
    let mut idx = 2u32;
    let mut i = 1u32;
    while (i as f64) <= n {
        let mut j = 0u32;
        while j < nary {
            ef(i, idx);
            idx += 1;
            j += 1;
        }
        i += 1;
    }
}

fn make_binary_tree(depth: u32, ef: &mut dyn FnMut(u32, u32)) {
    let n = (1u32 << depth) - 1;
    let mut i = 1u32;
    while i <= n {
        ef(i, 2 * i);
        ef(i, 2 * i + 1);
        i += 1;
    }
}

fn append_graph(graph: &mut Vec<Vec<u32>>, index: usize, r: u32) {
    while index >= graph.len() {
        graph.push(Vec::new());
    }
    graph[index].push(r);
}

fn construct_sierpinski(
    v1: u32,
    v2: u32,
    v3: u32,
    depth: u32,
    graph: &mut Vec<Vec<u32>>,
    last: &mut u32,
) {
    if depth > 0 {
        *last += 1;
        let v4 = *last;
        *last += 1;
        let v5 = *last;
        *last += 1;
        let v6 = *last;
        construct_sierpinski(v1, v4, v5, depth - 1, graph, last);
        construct_sierpinski(v2, v5, v6, depth - 1, graph, last);
        construct_sierpinski(v3, v4, v6, depth - 1, graph, last);
        return;
    }
    append_graph(graph, v1 as usize, v2);
    append_graph(graph, v1 as usize, v3);
    append_graph(graph, v2 as usize, v1);
    append_graph(graph, v2 as usize, v3);
    append_graph(graph, v3 as usize, v1);
    append_graph(graph, v3 as usize, v2);
}

fn make_sierpinski(depth: u32, ef: &mut dyn FnMut(u32, u32)) {
    let mut graph: Vec<Vec<u32>> = Vec::new();
    let mut last = 3u32;
    let d = depth.wrapping_sub(1);
    construct_sierpinski(1, 2, 3, d, &mut graph, &mut last);
    for (i, g) in graph.iter().enumerate().skip(1) {
        for &nghbr in g {
            if i < nghbr as usize {
                ef(i as u32, nghbr);
            }
        }
    }
}

fn construct_tetrix(
    v1: u32,
    v2: u32,
    v3: u32,
    v4: u32,
    depth: u32,
    graph: &mut Vec<Vec<u32>>,
    last: &mut u32,
) {
    if depth > 0 {
        let mut next = || {
            *last += 1;
            *last
        };
        let v5 = next();
        let v6 = next();
        let v7 = next();
        let v8 = next();
        let v9 = next();
        let v10 = next();
        construct_tetrix(v1, v5, v6, v8, depth - 1, graph, last);
        construct_tetrix(v2, v6, v7, v9, depth - 1, graph, last);
        construct_tetrix(v3, v5, v7, v10, depth - 1, graph, last);
        construct_tetrix(v4, v8, v9, v10, depth - 1, graph, last);
        return;
    }
    for (a, b, c) in [(v1, v2, v3), (v2, v1, v4), (v3, v1, v4), (v4, v1, v2)] {
        let _ = (a, b, c);
    }
    append_graph(graph, v1 as usize, v2);
    append_graph(graph, v1 as usize, v3);
    append_graph(graph, v1 as usize, v4);
    append_graph(graph, v2 as usize, v1);
    append_graph(graph, v2 as usize, v3);
    append_graph(graph, v2 as usize, v4);
    append_graph(graph, v3 as usize, v1);
    append_graph(graph, v3 as usize, v2);
    append_graph(graph, v3 as usize, v4);
    append_graph(graph, v4 as usize, v1);
    append_graph(graph, v4 as usize, v2);
    append_graph(graph, v4 as usize, v3);
}

fn make_tetrix(depth: u32, ef: &mut dyn FnMut(u32, u32)) {
    let mut graph: Vec<Vec<u32>> = Vec::new();
    let mut last = 4u32;
    let d = depth.wrapping_sub(1);
    construct_tetrix(1, 2, 3, 4, d, &mut graph, &mut last);
    for (i, g) in graph.iter().enumerate().skip(1) {
        for &nghbr in g {
            if i < nghbr as usize {
                ef(i as u32, nghbr);
            }
        }
    }
}

fn make_hypercube(dim: u32, ef: &mut dyn FnMut(u32, u32)) {
    let n = 1u32 << dim;
    let mut i = 0u32;
    while i < n {
        let mut j = 0u32;
        while j < dim {
            let neighbor = (i ^ (1u32 << j)) + 1;
            if i < neighbor {
                ef(i + 1, neighbor);
            }
            j += 1;
        }
        i += 1;
    }
}

fn make_trimesh(sz: u32, ef: &mut dyn FnMut(u32, u32)) {
    if sz == 1 {
        ef(1, 0);
        return;
    }
    ef(1, 2);
    ef(1, 3);
    let mut idx = 2u32;
    let mut i = 2u32;
    while i < sz {
        let mut j = 1u32;
        while j <= i {
            ef(idx, idx + i);
            ef(idx, idx + i + 1);
            if j < i {
                ef(idx, idx + 1);
            }
            idx += 1;
            j += 1;
        }
        i += 1;
    }
    let mut j = 1u32;
    while j < sz {
        ef(idx, idx + 1);
        idx += 1;
        j += 1;
    }
}

fn make_ball(w: u32, h: u32, ef: &mut dyn FnMut(u32, u32)) {
    make_cylinder(w, h, ef);
    let mut i = 1u32;
    while i <= h {
        ef(0, i);
        i += 1;
    }
    let cap = w * h + 1;
    let mut i = (w - 1) * h + 1;
    while i <= w * h {
        ef(i, cap);
        i += 1;
    }
}

fn make_random(h: u32, w: u32, rng: &mut Rng, ef: &mut dyn FnMut(u32, u32)) {
    assert!(h > 0);
    let ty = rng.rand() % 2;
    let mut size = 0u32;
    let mut depth = 0u32;
    while size <= h {
        size += 1u32 << depth;
        depth += 1;
    }
    depth -= 1;
    if size > h {
        size -= 1u32 << depth;
        depth -= 1;
    }
    if ty != 0 {
        make_binary_tree(depth, ef);
    } else {
        make_path(size, ef);
    }
    let mut i = 3u32;
    while i <= size {
        let mut j = 1u32;
        while j + 1 < i {
            let th = (rng.rand() as u32) % (size * size);
            if (th <= w * w && (i < 5 || (i + 4 > h && j + 4 > h))) || th <= w {
                ef(j, i);
            }
            j += 1;
        }
        i += 1;
    }
}

fn make_mobius(w: u32, h: u32, ef: &mut dyn FnMut(u32, u32)) {
    if h == 1 {
        eprintln!("Warning: degenerate Moebius strip of {w} vertices");
        make_path(w, ef);
        return;
    }
    if w == 1 {
        eprintln!("Warning: degenerate Moebius strip of {h} vertices");
        make_path(h, ef);
        return;
    }
    let mut i = 0u32;
    while i + 1 < w {
        let mut j = 1u32;
        while j < h {
            ef(j + i * h, j + (i + 1) * h);
            ef(j + i * h, j + 1 + i * h);
            j += 1;
        }
        i += 1;
    }
    let mut i = 1u32;
    while i < h {
        ef(i + (w - 1) * h, i + 1 + (w - 1) * h);
        i += 1;
    }
    let mut i = 1u32;
    while i < w {
        ef(i * h, (i + 1) * h);
        ef(i * h, (w - i) * h + 1);
        i += 1;
    }
    ef(1, w * h);
}

// Random rooted tree generator (graph_generator.c genCnt/genTree/treegen).
fn gen_cnt(nn: u32) -> Vec<u64> {
    let mut t = vec![0u64; nn as usize + 1];
    let mut nlast = 1u32;
    t[1] = 1;
    while nn > nlast {
        let mut sum = 0u64;
        let mut d = 1u32;
        while d <= nlast {
            let mut i = nlast + 1;
            let td = t[d as usize] * d as u64;
            let mut j = 1u32;
            while j <= nlast {
                if i <= d {
                    break;
                }
                i -= d;
                sum += t[i as usize] * td;
                j += 1;
            }
            d += 1;
        }
        nlast += 1;
        t[nlast as usize] = sum / (nlast as u64 - 1);
    }
    t
}

struct Tree {
    top: u32,
    root: u32,
    p: Vec<u32>,
}

impl Tree {
    fn new(sz: usize) -> Self {
        Tree {
            top: 0,
            root: 0,
            p: vec![0; sz],
        }
    }
    fn reset(&mut self) {
        self.root = 0;
        self.top = 0;
    }
    fn size(&self) -> u32 {
        self.top - self.root + 1
    }
    fn prev_root(&self) -> u32 {
        self.p[self.root as usize]
    }
    fn pop(&mut self) {
        self.root = self.prev_root();
    }
    fn add(&mut self, sz: u32) {
        self.p[(self.top + 1) as usize] = self.root;
        self.root = self.top + 1;
        self.top += sz;
        if sz > 1 {
            self.p[self.top as usize] = self.top - 1;
        }
    }
    fn dup(&mut self, j: u32) {
        let m = self.size();
        let l = self.root;
        let ll = self.prev_root();
        let ls = l + (j - 1) * m - 1;
        let mut i = l;
        while i <= ls {
            if (i - l) % m == 0 {
                self.p[(i + m) as usize] = ll;
            } else {
                self.p[(i + m) as usize] = self.p[i as usize] + m;
            }
            i += 1;
        }
        self.top = ls + m;
    }
}

fn push_stack(sp: &mut Vec<u32>, j: u32, d: u32) {
    sp.push(j);
    sp.push(d);
}

fn pop_stack(sp: &mut Vec<u32>) -> (u32, u32) {
    let d = sp.pop().unwrap_or(0);
    let j = sp.pop().unwrap_or(0);
    (j, d)
}

struct TreeGen {
    n: u32,
    t: Vec<u64>,
    sp: Vec<u32>,
    tree: Tree,
}

impl TreeGen {
    fn new(n: u32) -> Self {
        TreeGen {
            n,
            t: gen_cnt(n),
            sp: Vec::new(),
            tree: Tree::new(n as usize + 1),
        }
    }
    fn gen_tree(&mut self, rng: &mut Rng) {
        let mut n = self.n;
        loop {
            while n > 2 {
                let v = (n as u64 - 1) * self.t[n as usize];
                let mut z = rng.random_u64(v);
                let mut d;
                let mut j;
                let mut m;
                loop {
                    d = 0;
                    let mut more = true;
                    loop {
                        d += 1;
                        let td = d as u64 * self.t[d as usize];
                        m = n;
                        j = 0;
                        loop {
                            j += 1;
                            if m < d + 1 {
                                break;
                            }
                            m -= d;
                            if z < self.t[m as usize] * td {
                                more = false;
                                break;
                            }
                            z -= self.t[m as usize] * td;
                        }
                        if !more {
                            break;
                        }
                    }
                    if !more {
                        break;
                    }
                }
                push_stack(&mut self.sp, j, d);
                n = m;
            }
            self.tree.add(n);
            loop {
                let (j, d) = pop_stack(&mut self.sp);
                n = d;
                if n != 0 {
                    push_stack(&mut self.sp, j, 0);
                    break;
                }
                if j > 1 {
                    self.tree.dup(j);
                }
                if self.tree.top == self.n {
                    return;
                }
                self.tree.pop();
            }
        }
    }
    fn make_tree(&mut self, rng: &mut Rng, ef: &mut dyn FnMut(u32, u32)) {
        self.sp.clear();
        self.tree.reset();
        self.gen_tree(rng);
        let mut i = 2u32;
        while i <= self.tree.top {
            ef(self.tree.p[i as usize], i);
            i += 1;
        }
    }
}

fn opt_takes_arg(c: char) -> bool {
    matches!(
        c,
        'i' | 'M'
            | 'm'
            | 'n'
            | 'N'
            | 'c'
            | 'C'
            | 'g'
            | 'G'
            | 'h'
            | 'k'
            | 'b'
            | 'B'
            | 'o'
            | 'p'
            | 'r'
            | 'R'
            | 's'
            | 'S'
            | 't'
            | 'T'
            | 'u'
            | 'w'
    )
}
#[cold]
fn cold_missing_arg(cmd: &str, c: char) {
    eprintln!("{cmd}: option requires an argument -- '{c}'");
}
#[cold]
fn cold_depth_err(what: &str, max: usize) {
    eprintln!("depth of a {what} must be < {max}");
}
#[cold]
fn cold_sierpinski(d: u32) {
    eprint!("{d}D Sierpinski not implemented - use 2 or 3 ");
}
#[cold]
fn cold_unknown_flag(c: char) {
    eprintln!("Unrecognized flag \"-{c}\" - ignored");
}
fn parse_args(cmd: &str, args: &[String], opts: &mut Opts) -> Option<GraphType> {
    let mut graph_type = GraphType::Unknown;
    let mut i = 0usize;
    while i < args.len() {
        let arg = &args[i];
        if !arg.starts_with('-') || arg == "-" {
            i += 1;
            continue;
        }
        let chars: Vec<char> = arg.chars().skip(1).collect_vec();
        let mut ci = 0usize;
        while ci < chars.len() {
            let c = chars[ci];
            if c == '?' {
                usage(cmd, false);
            }
            let needs = opt_takes_arg(c);
            let val = if needs {
                if ci + 1 < chars.len() {
                    let rest: String = chars[ci + 1..].iter().copied().collect_string();
                    ci = chars.len();
                    rest
                } else if i + 1 < args.len() {
                    i += 1;
                    ci = chars.len();
                    args[i].clone()
                } else {
                    cold_missing_arg(cmd, c);
                    usage(cmd, true);
                }
            } else {
                ci += 1;
                String::new()
            };
            match c {
                'c' => {
                    graph_type = GraphType::Circle;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'C' => {
                    graph_type = GraphType::Cylinder;
                    if !set_two(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'M' => {
                    graph_type = GraphType::Mobius;
                    if !set_two(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'd' => opts.directed = true,
                'G' | 'g' => {
                    opts.is_partial = c == 'G';
                    graph_type = GraphType::Grid;
                    let fold = val.strip_prefix('f');
                    let (folded, rest) = if let Some(r) = fold {
                        opts.fold_val = 1;
                        (true, r)
                    } else {
                        (false, val.as_str())
                    };
                    let _ = folded;
                    if !set_two(cmd, rest, opts) {
                        errexit(cmd, c);
                    }
                }
                'h' => {
                    graph_type = GraphType::Hypercube;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                    if opts.graph_size1 > 31 {
                        cold_depth_err("hypercube", std::mem::size_of::<u32>() * 8 - 1);
                        std::process::exit(1);
                    }
                }
                'k' => {
                    graph_type = GraphType::Complete;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'b' => {
                    graph_type = GraphType::CompleteB;
                    if !set_two(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'B' => {
                    graph_type = GraphType::Ball;
                    if !set_two(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'm' => {
                    graph_type = GraphType::TriMesh;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'r' => {
                    graph_type = GraphType::RandomG;
                    if !set_two(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'R' => {
                    graph_type = GraphType::RandomT;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'n' => opts.pfx = val,
                'N' => opts.name = val,
                'o' => opts.outfile = Some(val),
                'p' => {
                    graph_type = GraphType::Path;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                'S' => {
                    graph_type = GraphType::Sierpinski;
                    if !set_two_opt(cmd, &val, opts, 2) {
                        errexit(cmd, c);
                    }
                    if opts.graph_size2 > 3 {
                        cold_sierpinski(opts.graph_size2);
                        errexit(cmd, c);
                    }
                }
                's' => {
                    graph_type = GraphType::Star;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                't' => {
                    graph_type = GraphType::Tree;
                    if !set_two_opt(cmd, &val, opts, 2) {
                        errexit(cmd, c);
                    }
                    if opts.graph_size1 > 31 && opts.graph_size2 == 2 {
                        cold_depth_err("binary tree", std::mem::size_of::<u32>() * 8 - 1);
                        std::process::exit(1);
                    }
                }
                'T' => {
                    graph_type = GraphType::Torus;
                    if !set_two_two_opt(cmd, &val, opts, 0) {
                        errexit(cmd, c);
                    }
                }
                'i' => {
                    let Some((v, _)) = read_pos(cmd, &val, false) else {
                        errexit(cmd, c);
                    };
                    opts.cnt = v;
                }
                'u' => {
                    let Some((seed, _)) = read_pos(cmd, &val, false) else {
                        errexit(cmd, c);
                    };
                    opts.seed = seed;
                }
                'v' => opts.verbose = true,
                'w' => {
                    graph_type = GraphType::Wheel;
                    if !set_one(cmd, &val, opts) {
                        errexit(cmd, c);
                    }
                }
                _ => {
                    cold_unknown_flag(c);
                    ci += 1;
                }
            }
        }
        i += 1;
    }
    Some(graph_type)
}

fn run() -> i32 {
    graphviz::ir_path::note_tool_invocation("gvgen");
    let args: Vec<String> = env::args().collect_vec();
    let cmd = args.first().map(String::as_str).unwrap_or("gvgen");
    let mut opts = Opts {
        cnt: 1,
        seed: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(1),
        ..Opts::default()
    };
    let graph_type = parse_args(cmd, &args[1..], &mut opts).unwrap_or(GraphType::Unknown);
    if graph_type == GraphType::Unknown {
        eprintln!("Graph type not set");
        usage(cmd, true);
    }
    let sink: Box<dyn Write> = match &opts.outfile {
        Some(path) if path != "-" => match File::create(path) {
            Ok(f) => Box::new(BufWriter::new(f)),
            Err(e) => {
                eprintln!("{cmd}: cannot open {path}: {e}");
                return 1;
            }
        },
        _ => Box::new(BufWriter::new(io::stdout())),
    };
    let em = std::cell::RefCell::new(Emitter {
        out: sink,
        directed: opts.directed,
        pfx: opts.pfx.clone(),
        pending: Vec::new(),
    });
    {
        let mut e = em.borrow_mut();
        let _ = if opts.directed {
            writeln!(e.out, "digraph {}{{", opts.name)
        } else {
            writeln!(e.out, "graph {}{{", opts.name)
        };
    }
    let mut rng = Rng::new(opts.seed);
    {
        let mut ef = |t: u32, h: u32| em.borrow_mut().edge(t, h);
        match graph_type {
            GraphType::Grid => make_square_grid(
                opts.graph_size1,
                opts.graph_size2,
                opts.fold_val,
                opts.is_partial,
                &mut ef,
            ),
            GraphType::Circle => make_circle(opts.graph_size1, &mut ef),
            GraphType::Path => make_path(opts.graph_size1, &mut ef),
            GraphType::Tree => {
                if opts.graph_size2 == 2 {
                    make_binary_tree(opts.graph_size1, &mut ef);
                } else {
                    make_tree(opts.graph_size1, opts.graph_size2, &mut ef);
                }
            }
            GraphType::TriMesh => make_trimesh(opts.graph_size1, &mut ef),
            GraphType::Ball => make_ball(opts.graph_size1, opts.graph_size2, &mut ef),
            GraphType::Torus => {
                if opts.parm1 == 0 && opts.parm2 == 0 {
                    make_torus(opts.graph_size1, opts.graph_size2, &mut ef);
                } else {
                    make_twisted_torus(
                        opts.graph_size1,
                        opts.graph_size2,
                        opts.parm1,
                        opts.parm2,
                        &mut ef,
                    );
                }
            }
            GraphType::Cylinder => make_cylinder(opts.graph_size1, opts.graph_size2, &mut ef),
            GraphType::Mobius => make_mobius(opts.graph_size1, opts.graph_size2, &mut ef),
            GraphType::Sierpinski => {
                if opts.graph_size2 == 2 {
                    make_sierpinski(opts.graph_size1, &mut ef);
                } else {
                    make_tetrix(opts.graph_size1, &mut ef);
                }
            }
            GraphType::Complete => make_complete(opts.graph_size1, &mut ef),
            GraphType::RandomG => {
                make_random(opts.graph_size1, opts.graph_size2, &mut rng, &mut ef)
            }
            GraphType::RandomT => {
                let mut tg = TreeGen::new(opts.graph_size1);
                for i in 1..=opts.cnt {
                    tg.make_tree(&mut rng, &mut ef);
                    if i != opts.cnt {
                        em.borrow_mut().close_open();
                    }
                }
                make_random(opts.graph_size1, opts.graph_size2, &mut rng, &mut ef);
            }
            GraphType::CompleteB => make_complete_b(opts.graph_size1, opts.graph_size2, &mut ef),
            GraphType::Hypercube => make_hypercube(opts.graph_size1, &mut ef),
            GraphType::Star => make_star(opts.graph_size1, &mut ef),
            GraphType::Wheel => make_wheel(opts.graph_size1, &mut ef),
            GraphType::Unknown => {}
        }
    }
    let mut em = em.into_inner();
    let _ = em.flush();
    let _ = writeln!(em.out, "}}");
    let _ = em.out.flush();
    0
}

fn main() -> ExitCode {
    ExitCode::from(run() as u8)
}
use graphviz::common::iter::IteratorExt as _;
