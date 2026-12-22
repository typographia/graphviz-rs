//! ELK 0.12.0 force and stress graph layout engines.
//!
//! Ported from the reference ELK 0.12.0 behaviour (via the d2-elk-go port):
//! Fruchterman-Reingold/Eades force models on particle graphs with connected
//! component splitting/recombination, and localized stress majorization on
//! top of the force initial layout.  Coordinates are ELK points (y down).
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::elk_common::{
    self, JavaRandom, Spacing, V2, edge_attr_bool, edge_attr_f64, edge_attr_i64, edge_label_text,
    node_attr_bool, node_attr_i64, node_sizes_pt, opt_bool, opt_enum, opt_f64_min, opt_i64,
    opt_i64_min, padding, supply_routes, write_center_pt,
};

const ANCHOR_FORCE: &str = "layout/elk-force";
const ANCHOR_STRESS: &str = "layout/elk-stress";
const DISPLACEMENT_BOUND_FACTOR: f64 = 16.0;

#[derive(Clone)]
struct ForceOptions {
    model: String,
    iterations: i64,
    temperature: f64,
    repulsion: f64,
    repulsive_power: i64,
    spacing: f64,
    edge_label_spacing: f64,
    aspect: f64,
    separate: bool,
    interactive: bool,
    edge_labels_inline: bool,
    padding: Spacing,
    seed: i64,
    node_priority: i64,
    edge_priority: i64,
}

fn parse_force_options(g: &Graph, anchor: &'static str) -> Result<ForceOptions, LayoutFailure> {
    Ok(ForceOptions {
        model: opt_enum(
            g,
            "elk.force.model",
            "FRUCHTERMAN_REINGOLD",
            &["FRUCHTERMAN_REINGOLD", "EADES"],
            anchor,
        )?,
        iterations: opt_i64_min(g, "elk.force.iterations", 300, 0, anchor)?,
        temperature: opt_f64_min(g, "elk.force.temperature", 0.001, 0.0, anchor)?,
        repulsion: opt_f64_min(g, "elk.force.repulsion", 5.0, 0.0, anchor)?,
        repulsive_power: opt_i64_min(g, "elk.force.repulsivePower", 0, 0, anchor)?,
        spacing: opt_f64_min(g, "elk.spacing.nodeNode", 80.0, 0.0, anchor)?,
        edge_label_spacing: opt_f64_min(g, "elk.spacing.edgeLabel", 5.0, 0.0, anchor)?,
        aspect: opt_f64_min(g, "elk.aspectRatio", 1.6, 0.0, anchor)?,
        separate: opt_bool(g, "elk.separateConnectedComponents", true, anchor)?,
        interactive: opt_bool(g, "elk.interactive", false, anchor)?,
        edge_labels_inline: opt_bool(g, "elk.edgeLabels.inline", false, anchor)?,
        padding: padding(g, 50.0, anchor)?,
        seed: opt_i64(g, "elk.randomSeed", 1, anchor)?,
        node_priority: opt_i64(g, "elk.priority", 1, anchor)?,
        edge_priority: opt_i64(g, "elk.priority", 1, anchor)?,
    })
}

#[derive(Clone)]
struct FNode {
    center: V2,
    size: V2,
    priority: i32,
}

#[derive(Clone)]
struct FLabel {
    orig_edge: usize,
    size: V2,
    priority: i32,
    inline: bool,
    spacing: f64,
    pos: V2, // top-left
    edge_idx: usize,
}

#[derive(Clone)]
struct FEdge {
    orig_edge: usize,
    source: usize,
    target: usize,
    priority: i32,
    repulsive_power: i64,
    labels: Vec<usize>,
    bendpoints: Vec<V2>,
}

#[derive(Clone)]
struct FGraph {
    nodes: Vec<FNode>,
    edges: Vec<FEdge>,
    labels: Vec<FLabel>,
    opts: ForceOptions,
}

fn clip_vector(vector: V2, width: f64, height: f64) -> V2 {
    let hw = width / 2.0;
    let hh = height / 2.0;
    let mut xs = 1.0;
    let mut ys = 1.0;
    if vector.x.abs() > hw {
        xs = hw / vector.x.abs();
    }
    if vector.y.abs() > hh {
        ys = hh / vector.y.abs();
    }
    vector.scale(xs.min(ys))
}

fn edge_source_point(fg: &FGraph, e: &FEdge) -> V2 {
    let s = &fg.nodes[e.source];
    let t = &fg.nodes[e.target];
    s.center
        .add(clip_vector(t.center.sub(s.center), s.size.x, s.size.y))
}

fn edge_target_point(fg: &FGraph, e: &FEdge) -> V2 {
    let s = &fg.nodes[e.source];
    let t = &fg.nodes[e.target];
    t.center
        .add(clip_vector(s.center.sub(t.center), t.size.x, t.size.y))
}

fn refresh_label(fg: &mut FGraph, label_idx: usize) {
    let label = fg.labels[label_idx].clone();
    let edge = fg.edges[label.edge_idx].clone();
    let source = fg.nodes[edge.source].center;
    let target = fg.nodes[edge.target].center;
    let mut out = label.pos;
    if label.inline {
        out = source
            .add(target.sub(source).scale(0.5))
            .sub(label.size.scale(0.5));
    } else {
        let spacing = label.spacing;
        if source.x >= target.x {
            if source.y >= target.y {
                out.x = target.x + (source.x - target.x) / 2.0 + spacing;
                out.y = target.y + (source.y - target.y) / 2.0 - spacing - label.size.y;
            } else {
                out.x = target.x + (source.x - target.x) / 2.0 + spacing;
                out.y = source.y + (target.y - source.y) / 2.0 + spacing;
            }
        } else if source.y >= target.y {
            out.x = source.x + (target.x - source.x) / 2.0 + spacing;
            out.y = target.y + (source.y - target.y) / 2.0 + spacing;
        } else {
            out.x = source.x + (target.x - source.x) / 2.0 + spacing;
            out.y = source.y + (target.y - source.y) / 2.0 - spacing - label.size.y;
        }
    }
    fg.labels[label_idx].pos = out;
}

fn build_fgraph(
    g: &Graph,
    nlist: &[usize],
    opts: &ForceOptions,
    override_centers: Option<&[V2]>,
) -> FGraph {
    let n = nlist.len();
    let (w, h) = node_sizes_pt(g, nlist);
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let center = if let Some(centers) = override_centers {
            centers
                .get(i)
                .copied()
                .unwrap_or(V2::new(w[i] / 2.0, h[i] / 2.0))
        } else {
            let (tlx, tly) = elk_common::input_top_left_pt(g, nlist[i], i, &w, &h);
            V2::new(tlx + w[i] / 2.0, tly + h[i] / 2.0)
        };
        let priority = node_attr_i64(g, nlist[i], "elk.priority", opts.node_priority) as i32;
        nodes.push(FNode {
            center,
            size: V2::new(w[i].max(1.0), h[i].max(1.0)),
            priority,
        });
    }
    let mut index = std::collections::HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut edges = Vec::new();
    let mut labels = Vec::new();
    // ELK importer order: for each source child in model order, scan the
    // containing graph's edge list in model order.
    for source_i in 0..n {
        let source_id = nlist[source_i];
        for (global, ge) in g.edges.iter().enumerate() {
            if ge.tail != source_id {
                continue;
            }
            let Some(&target_i) = index.get(&ge.head) else {
                continue;
            };
            if target_i == source_i {
                continue;
            }
            let edge_priority = edge_attr_i64(g, global, "elk.priority", opts.edge_priority) as i32;
            let repulsive_power =
                edge_attr_i64(g, global, "elk.force.repulsivePower", opts.repulsive_power).max(0);
            let mut label_ids = Vec::new();
            let edge_idx = edges.len();
            if let Some(text) = edge_label_text(g, global) {
                let (lw, lh) = elk_common::edge_label_dims(&text);
                let inline =
                    edge_attr_bool(g, global, "elk.edgeLabels.inline", opts.edge_labels_inline);
                let spacing =
                    edge_attr_f64(g, global, "elk.spacing.edgeLabel", opts.edge_label_spacing);
                let priority = edge_attr_i64(g, global, "elk.priority", 1) as i32;
                labels.push(FLabel {
                    orig_edge: global,
                    size: V2::new(lw.max(1.0), lh.max(1.0)),
                    priority,
                    inline,
                    spacing,
                    pos: V2::default(),
                    edge_idx,
                });
                label_ids.push(labels.len() - 1);
            }
            edges.push(FEdge {
                orig_edge: global,
                source: source_i,
                target: target_i,
                priority: edge_priority,
                repulsive_power,
                labels: label_ids,
                bendpoints: Vec::new(),
            });
        }
    }
    let mut fg = FGraph {
        nodes,
        edges,
        labels,
        opts: opts.clone(),
    };
    for li in 0..fg.labels.len() {
        refresh_label(&mut fg, li);
    }
    fg
}

#[derive(Clone, Default)]
struct Comp {
    nodes: Vec<usize>,
    edges: Vec<usize>,
}

fn split_fgraph(fg: &FGraph, separate: bool) -> Vec<Comp> {
    if !separate {
        return vec![Comp {
            nodes: (0..fg.nodes.len()).collect(),
            edges: (0..fg.edges.len()).collect(),
        }];
    }
    let mut incidence: Vec<Vec<usize>> = vec![Vec::new(); fg.nodes.len()];
    for (ei, e) in fg.edges.iter().enumerate() {
        incidence[e.source].push(ei);
        incidence[e.target].push(ei);
    }
    let mut visited = vec![false; fg.nodes.len()];
    fn dfs(
        node: usize,
        last: Option<usize>,
        visited: &mut [bool],
        comp: &mut Comp,
        fg: &FGraph,
        incidence: &[Vec<usize>],
    ) {
        if visited[node] {
            return;
        }
        visited[node] = true;
        comp.nodes.push(node);
        for &ei in &incidence[node] {
            let edge = &fg.edges[ei];
            if Some(edge.target) == last || Some(edge.source) == last {
                continue;
            }
            if edge.source != node {
                dfs(edge.source, Some(node), visited, comp, fg, incidence);
            }
            if edge.target != node {
                dfs(edge.target, Some(node), visited, comp, fg, incidence);
            }
            comp.edges.push(ei);
        }
    }
    let mut components: Vec<Comp> = Vec::new();
    for node in 0..fg.nodes.len() {
        if visited[node] {
            continue;
        }
        let mut comp = Comp::default();
        dfs(node, None, &mut visited, &mut comp, fg, &incidence);
        components.push(comp);
    }
    components
}

struct LocalEdge {
    g_edge: usize,
    source: usize,
    target: usize,
    priority: i32,
    label_pidx: Vec<usize>,
    bend_indices: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum PKind {
    Node(usize),
    Label(usize),
    Bend(usize),
}

#[derive(Clone, Copy)]
struct Particle {
    pos: V2,
    size: V2,
    disp: V2,
    priority: i32,
    kind: PKind,
}

fn vector_len(v: V2) -> f64 {
    let xs = v.x * v.x;
    let ys = v.y * v.y;
    (xs + ys).sqrt()
}

fn radius(p: &Particle) -> f64 {
    vector_len(p.size) / 2.0
}

struct CompWork {
    particles: Vec<Particle>,
    edges: Vec<LocalEdge>,
    adj: Vec<Vec<i32>>,
    node_pidx: Vec<usize>,
}

impl CompWork {
    fn connection(&self, forcer: &Particle, forcee: &Particle) -> i32 {
        match (forcer.kind, forcee.kind) {
            (PKind::Node(a), PKind::Node(b)) => self.adj[a][b] + self.adj[b][a],
            (PKind::Bend(e1), PKind::Bend(e2))
                if self.edges[e1].g_edge == self.edges[e2].g_edge =>
            {
                self.edges[e2].priority
            }
            (PKind::Bend(_), PKind::Bend(_)) => 0,
            _ => 0,
        }
    }
}

fn edge_points_dynamic(particles: &[Particle], node_pidx: &[usize], edge: &LocalEdge) -> (V2, V2) {
    let s = particles[node_pidx[edge.source]];
    let t = particles[node_pidx[edge.target]];
    let sp = s.pos.add(clip_vector(t.pos.sub(s.pos), s.size.x, s.size.y));
    let tp = t.pos.add(clip_vector(s.pos.sub(t.pos), t.size.x, t.size.y));
    (sp, tp)
}

fn distribute_bends(particles: &mut [Particle], node_pidx: &[usize], edge: &LocalEdge) {
    let count = edge.bend_indices.len();
    if count == 0 {
        return;
    }
    let s = particles[node_pidx[edge.source]].pos;
    let t = particles[node_pidx[edge.target]].pos;
    let factor = 1.0 / (count as f64 + 1.0);
    let diff = t.sub(s);
    let increment = V2::new(diff.x * factor, diff.y * factor);
    let mut position = s;
    for &bi in &edge.bend_indices {
        position = position.add(increment);
        particles[bi].pos = position;
    }
}

fn avoid_same_position(work: &mut CompWork, rng: &mut JavaRandom, forcer: usize, forcee: usize) {
    loop {
        let pf = work.particles[forcer];
        let pe = work.particles[forcee];
        if pf.pos.x != pe.pos.x || pf.pos.y != pe.pos.y {
            return;
        }
        match (pf.kind, pe.kind) {
            (PKind::Bend(e1), PKind::Bend(e2)) => {
                let (s1, t1) = {
                    let edge = &work.edges[e1];
                    edge_points_dynamic(&work.particles, &work.node_pidx, edge)
                };
                let v1 = t1.sub(s1);
                let l1 = vector_len(v1);
                if l1 > 0.0 {
                    let p = work.particles[forcer].pos;
                    work.particles[forcer].pos = p.add(V2::new(v1.x / l1 * 2.0, -v1.y / l1 * 2.0));
                }
                let (s2, t2) = {
                    let edge = &work.edges[e2];
                    edge_points_dynamic(&work.particles, &work.node_pidx, edge)
                };
                let v2 = t2.sub(s2);
                let l2 = vector_len(v2);
                if l2 > 0.0 {
                    let p = work.particles[forcer].pos;
                    work.particles[forcer].pos = p.add(V2::new(v2.x / l2 * 2.0, -v2.y / l2 * 2.0));
                }
            }
            _ => {
                let dx = rng.next_double() - 0.5;
                let dy = rng.next_double() - 0.5;
                work.particles[forcer].pos.x += dx;
                work.particles[forcer].pos.y += dy;
                let dx2 = rng.next_double() - 0.5;
                let dy2 = rng.next_double() - 0.5;
                work.particles[forcee].pos.x += dx2;
                work.particles[forcee].pos.y += dy2;
            }
        }
    }
}

fn fr_repulsive(distance: f64, k: f64) -> f64 {
    let ks = k * k;
    if distance > 0.0 {
        ks / distance
    } else {
        ks * 100.0
    }
}

fn fr_attractive(distance: f64, k: f64) -> f64 {
    let ds = distance * distance;
    ds / k
}

fn eades_repulsive(distance: f64, factor: f64) -> f64 {
    if distance > 0.0 {
        let ds = distance * distance;
        factor / ds
    } else {
        factor * 100.0
    }
}

fn eades_attractive(distance: f64, spring_length: f64) -> f64 {
    if distance > 0.0 {
        (distance / spring_length).ln()
    } else {
        -100.0
    }
}

#[derive(Clone, Copy)]
enum ModelState {
    Fr {
        k: f64,
        temperature: f64,
        threshold: f64,
    },
    Eades {
        spring_length: f64,
        repulsion: f64,
    },
}

fn calculate_displacement(
    work: &mut CompWork,
    rng: &mut JavaRandom,
    forcee: usize,
    forcer: usize,
    model: ModelState,
) -> V2 {
    avoid_same_position(work, rng, forcer, forcee);
    let pf = work.particles[forcer];
    let pe = work.particles[forcee];
    let displacement = pe.pos.sub(pf.pos);
    let length = vector_len(displacement);
    if length == 0.0 {
        return V2::default();
    }
    let distance = (length - radius(&pf) - radius(&pe)).max(0.0);
    let connection = work.connection(&pf, &pe);
    match model {
        ModelState::Fr { k, temperature, .. } => {
            let mut force = fr_repulsive(distance, k) * pf.priority as f64;
            if connection > 0 {
                let attraction = fr_attractive(distance, k) * connection as f64;
                force -= attraction;
            }
            let scaled = force * temperature;
            let scale = scaled / length;
            displacement.scale(scale)
        }
        ModelState::Eades {
            spring_length,
            repulsion,
        } => {
            let force = if connection > 0 {
                -eades_attractive(distance, spring_length) * connection as f64
            } else {
                eades_repulsive(distance, repulsion) * pf.priority as f64
            };
            let scale = force / length;
            displacement.scale(scale)
        }
    }
}

fn layout_component(fg: &mut FGraph, comp: &Comp, rng: &mut JavaRandom) {
    if comp.nodes.is_empty() {
        return;
    }
    let node_count = fg.nodes.len();
    let mut node_pidx = vec![usize::MAX; node_count];
    let mut particles: Vec<Particle> = Vec::new();
    for &ni in &comp.nodes {
        node_pidx[ni] = particles.len();
        let node = &fg.nodes[ni];
        particles.push(Particle {
            pos: node.center,
            size: node.size,
            disp: V2::default(),
            priority: node.priority,
            kind: PKind::Node(ni),
        });
    }
    let mut local_edges: Vec<LocalEdge> = Vec::with_capacity(comp.edges.len());
    for &ge in &comp.edges {
        let e = &fg.edges[ge];
        local_edges.push(LocalEdge {
            g_edge: ge,
            source: e.source,
            target: e.target,
            priority: e.priority,
            label_pidx: Vec::new(),
            bend_indices: Vec::new(),
        });
    }
    // Labels: edge occurrence order, then each edge's labels.
    for le in &mut local_edges {
        let labels = fg.edges[le.g_edge].labels.clone();
        for li in labels {
            let label = &fg.labels[li];
            le.label_pidx.push(particles.len());
            particles.push(Particle {
                pos: label.pos,
                size: label.size,
                disp: V2::default(),
                priority: label.priority,
                kind: PKind::Label(li),
            });
        }
    }
    // Bendpoints in edge order.
    for ei in 0..local_edges.len() {
        let rep = fg.edges[local_edges[ei].g_edge].repulsive_power.max(0) as usize;
        for _ in 0..rep {
            let bi = particles.len();
            particles.push(Particle {
                pos: V2::default(),
                size: V2::default(),
                disp: V2::default(),
                priority: 1,
                kind: PKind::Bend(ei),
            });
            local_edges[ei].bend_indices.push(bi);
        }
    }
    let mut adj = vec![vec![0i32; node_count]; node_count];
    for le in &local_edges {
        adj[le.source][le.target] += le.priority;
    }
    let displacement_bound = ((comp.nodes.len() as f64 * DISPLACEMENT_BOUND_FACTOR)
        + comp.edges.len() as f64)
        .max(DISPLACEMENT_BOUND_FACTOR * DISPLACEMENT_BOUND_FACTOR);
    let opts = fg.opts.clone();
    if !opts.interactive {
        let position_scale = comp.nodes.len() as f64;
        for &ni in &comp.nodes {
            let pi = node_pidx[ni];
            particles[pi].pos.x = rng.next_double() * position_scale;
            particles[pi].pos.y = rng.next_double() * position_scale;
        }
    }
    let mut work = CompWork {
        particles,
        edges: local_edges,
        adj,
        node_pidx,
    };
    // Distribute bendpoints after initialization (uses initialized positions).
    for edge in &work.edges {
        distribute_bends(&mut work.particles, &work.node_pidx, edge);
    }

    let is_fr = opts.model == "FRUCHTERMAN_REINGOLD";
    let mut model = if is_fr {
        let mut total_width = 0.0;
        let mut total_height = 0.0;
        for &ni in &comp.nodes {
            total_width += fg.nodes[ni].size.x;
            total_height += fg.nodes[ni].size.y;
        }
        let area = total_width * total_height;
        let c = opts.spacing * 0.01;
        let k = if comp.nodes.is_empty() {
            0.0
        } else {
            (area / (2.0 * comp.nodes.len() as f64)).sqrt() * c
        };
        let threshold = if opts.iterations > 0 {
            opts.temperature / opts.iterations as f64
        } else {
            f64::INFINITY
        };
        ModelState::Fr {
            k,
            temperature: opts.temperature,
            threshold,
        }
    } else {
        ModelState::Eades {
            spring_length: opts.spacing,
            repulsion: opts.repulsion,
        }
    };

    let mut iteration: i64 = 0;
    loop {
        let more = match model {
            ModelState::Fr { temperature, .. } => temperature > 0.0,
            ModelState::Eades { .. } => iteration < opts.iterations,
        };
        if !more {
            break;
        }
        // iterationDone()
        for edge in &work.edges {
            for &lpi in &edge.label_pidx {
                if let PKind::Label(li) = work.particles[lpi].kind {
                    let s = work.particles[work.node_pidx[edge.source]].pos;
                    let t = work.particles[work.node_pidx[edge.target]].pos;
                    let label = &fg.labels[li];
                    let mut out = work.particles[lpi].pos;
                    if label.inline {
                        out = s.add(t.sub(s).scale(0.5)).sub(label.size.scale(0.5));
                    } else {
                        let spacing = label.spacing;
                        if s.x >= t.x {
                            if s.y >= t.y {
                                out.x = t.x + (s.x - t.x) / 2.0 + spacing;
                                out.y = t.y + (s.y - t.y) / 2.0 - spacing - label.size.y;
                            } else {
                                out.x = t.x + (s.x - t.x) / 2.0 + spacing;
                                out.y = s.y + (t.y - s.y) / 2.0 + spacing;
                            }
                        } else if s.y >= t.y {
                            out.x = s.x + (t.x - s.x) / 2.0 + spacing;
                            out.y = t.y + (s.y - t.y) / 2.0 + spacing;
                        } else {
                            out.x = s.x + (t.x - s.x) / 2.0 + spacing;
                            out.y = s.y + (t.y - s.y) / 2.0 - spacing - label.size.y;
                        }
                    }
                    work.particles[lpi].pos = out;
                }
            }
            distribute_bends(&mut work.particles, &work.node_pidx, edge);
        }
        if let ModelState::Fr {
            temperature,
            threshold,
            ..
        } = &mut model
        {
            *temperature -= *threshold;
        }
        let plen = work.particles.len();
        for fi in 0..plen {
            for ci in 0..plen {
                if ci == fi {
                    continue;
                }
                let d = calculate_displacement(&mut work, rng, fi, ci, model);
                work.particles[fi].disp = work.particles[fi].disp.add(d);
            }
        }
        for p in work.particles.iter_mut() {
            let mut d = p.disp;
            d.x = d.x.clamp(-displacement_bound, displacement_bound);
            d.y = d.y.clamp(-displacement_bound, displacement_bound);
            p.pos = p.pos.add(d);
            p.disp = V2::default();
        }
        iteration += 1;
    }

    // Write particle positions back into the graph model.
    for p in &work.particles {
        match p.kind {
            PKind::Node(ni) => fg.nodes[ni].center = p.pos,
            PKind::Label(li) => fg.labels[li].pos = p.pos,
            PKind::Bend(_) => {}
        }
    }
    for ei in 0..work.edges.len() {
        let ge = work.edges[ei].g_edge;
        for &bi in &work.edges[ei].bend_indices {
            let pos = work.particles[bi].pos;
            fg.edges[ge].bendpoints.push(pos);
        }
    }
    // Keep the compiler aware of refresh_component_labels as a shared helper.
}

fn recombine(fg: &mut FGraph, components: &[Comp]) {
    if components.len() <= 1 {
        return;
    }
    struct BoxInfo {
        min: V2,
        max: V2,
        priority: i32,
    }
    let mut boxes = Vec::with_capacity(components.len());
    for comp in components {
        let mut min_x = f64::MAX;
        let mut min_y = f64::MAX;
        let mut max_x = f64::MIN;
        let mut max_y = f64::MIN;
        let mut priority = 0i32;
        for &ni in &comp.nodes {
            let node = &fg.nodes[ni];
            priority += node.priority;
            min_x = min_x.min(node.center.x - node.size.x / 2.0);
            min_y = min_y.min(node.center.y - node.size.y / 2.0);
            max_x = max_x.max(node.center.x + node.size.x / 2.0);
            max_y = max_y.max(node.center.y + node.size.y / 2.0);
        }
        if comp.nodes.is_empty() {
            min_x = 0.0;
            min_y = 0.0;
            max_x = 0.0;
            max_y = 0.0;
        }
        boxes.push(BoxInfo {
            min: V2::new(min_x, min_y),
            max: V2::new(max_x, max_y),
            priority,
        });
    }
    let mut order: Vec<usize> = (0..components.len()).collect();
    order.sort_by(|&a, &b| {
        let pa = boxes[a].priority;
        let pb = boxes[b].priority;
        if pa != pb {
            return pb.cmp(&pa);
        }
        let sa = boxes[a].max.sub(boxes[a].min);
        let sb = boxes[b].max.sub(boxes[b].min);
        (sa.x * sa.y)
            .partial_cmp(&(sb.x * sb.y))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut max_row_width = 0.0f64;
    let mut total_area = 0.0f64;
    for b in &boxes {
        let size = b.max.sub(b.min);
        max_row_width = max_row_width.max(size.x);
        total_area += size.x * size.y;
    }
    let aspect = fg.opts.aspect;
    max_row_width = max_row_width.max((total_area.sqrt() as f32) as f64 * aspect);
    let spacing = fg.opts.spacing;
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut highest = 0.0f64;
    for &ci in &order {
        let b = &boxes[ci];
        let size = b.max.sub(b.min);
        if x + size.x > max_row_width {
            x = 0.0;
            y += highest + spacing;
            highest = 0.0;
        }
        let offset = V2::new(x - b.min.x, y - b.min.y);
        for &ni in &components[ci].nodes {
            fg.nodes[ni].center = fg.nodes[ni].center.add(offset);
        }
        for &ge in &components[ci].edges {
            for bp in fg.edges[ge].bendpoints.iter_mut() {
                *bp = bp.add(offset);
            }
            for li in fg.edges[ge].labels.clone() {
                fg.labels[li].pos = fg.labels[li].pos.add(offset);
            }
        }
        highest = highest.max(size.y);
        x += size.x + spacing;
    }
}

fn apply_fgraph_layout(
    g: &Graph,
    nlist: &[usize],
    fg: &FGraph,
    pos_by_id: &mut [Vec<f64>],
    publish: bool,
    ctx: &mut crate::layout::LayoutCtx,
) {
    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = f64::MIN;
    for node in &fg.nodes {
        min_x = min_x.min(node.center.x - node.size.x / 2.0);
        min_y = min_y.min(node.center.y - node.size.y / 2.0);
        max_x = max_x.max(node.center.x + node.size.x / 2.0);
        max_y = max_y.max(node.center.y + node.size.y / 2.0);
    }
    for edge in &fg.edges {
        for &bp in &edge.bendpoints {
            min_x = min_x.min(bp.x);
            min_y = min_y.min(bp.y);
            max_x = max_x.max(bp.x);
            max_y = max_y.max(bp.y);
        }
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        min_y = 0.0;
    }
    let offset = V2::new(fg.opts.padding.left - min_x, fg.opts.padding.top - min_y);
    for (i, node) in fg.nodes.iter().enumerate() {
        if let Some(id) = nlist.get(i) {
            let _ = id;
            write_center_pt(
                pos_by_id,
                i,
                node.center.x + offset.x,
                node.center.y + offset.y,
            );
        }
    }
    if !publish {
        return;
    }
    let n_edges = g.edges.len();
    let mut routes: Vec<Option<Vec<V2>>> = vec![None; n_edges];
    let mut labels_centers: Vec<Option<V2>> = vec![None; n_edges];
    for edge in &fg.edges {
        let sp = edge_source_point(fg, edge).add(offset);
        let tp = edge_target_point(fg, edge).add(offset);
        let mut pts = Vec::with_capacity(edge.bendpoints.len() + 2);
        pts.push(sp);
        for &bp in &edge.bendpoints {
            pts.push(bp.add(offset));
        }
        pts.push(tp);
        if edge.orig_edge < n_edges {
            routes[edge.orig_edge] = Some(pts);
        }
    }
    for label in &fg.labels {
        if label.orig_edge < n_edges {
            let center = label.pos.add(offset).add(label.size.scale(0.5));
            labels_centers[label.orig_edge] = Some(center);
        }
    }
    supply_routes(g, &routes, &labels_centers, ctx);
}

fn execute_force(fg: &mut FGraph) {
    let components = split_fgraph(fg, fg.opts.separate);
    let mut rng = JavaRandom::new(fg.opts.seed);
    for comp in &components {
        layout_component(fg, comp, &mut rng);
    }
    recombine(fg, &components);
}

pub(crate) fn solve_force(
    g: &Graph,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    if nlist.is_empty() {
        return Ok(());
    }
    let opts = parse_force_options(g, ANCHOR_FORCE)?;
    let mut fg = build_fgraph(g, nlist, &opts, None);
    execute_force(&mut fg);
    apply_fgraph_layout(g, nlist, &fg, pos_by_id, true, ctx);
    Ok(())
}

fn stress_distance(a: V2, b: V2) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let xs = dx * dx;
    let ys = dy * dy;
    (xs + ys).sqrt()
}

struct StressOptions {
    desired_edge_length: f64,
    dimension: String,
    epsilon: f64,
    iteration_limit: i64,
    fixed: bool,
}

fn parse_stress_options(g: &Graph) -> Result<StressOptions, LayoutFailure> {
    let limit = if elk_common::graph_str(g, "elk.stress.iterationLimit").is_some() {
        opt_i64_min(g, "elk.stress.iterationLimit", 2147483647, 0, ANCHOR_STRESS)?
    } else if elk_common::graph_str(g, "elk.stress.iterations").is_some() {
        opt_i64_min(g, "elk.stress.iterations", 2147483647, 0, ANCHOR_STRESS)?
    } else {
        2147483647
    };
    Ok(StressOptions {
        desired_edge_length: opt_f64_min(
            g,
            "elk.stress.desiredEdgeLength",
            100.0,
            0.0,
            ANCHOR_STRESS,
        )?,
        dimension: opt_enum(
            g,
            "elk.stress.dimension",
            "XY",
            &["XY", "X", "Y"],
            ANCHOR_STRESS,
        )?,
        epsilon: opt_f64_min(g, "elk.stress.epsilon", 10e-4, 0.0, ANCHOR_STRESS)?,
        iteration_limit: limit,
        fixed: opt_bool(g, "elk.stress.fixed", false, ANCHOR_STRESS)?,
    })
}

fn run_majorization(
    fg: &mut FGraph,
    comp: &Comp,
    g: &Graph,
    nlist: &[usize],
    opts: &StressOptions,
) {
    let m = comp.nodes.len();
    if m <= 1 {
        return;
    }
    let mut local_of = std::collections::HashMap::with_capacity(m);
    for (i, &ni) in comp.nodes.iter().enumerate() {
        local_of.insert(ni, i);
    }
    let mut pos: Vec<V2> = comp.nodes.iter().map(|&ni| fg.nodes[ni].center).collect();
    let mut fixed: Vec<bool> = comp
        .nodes
        .iter()
        .map(|&ni| node_attr_bool(g, nlist[ni], "elk.stress.fixed", opts.fixed))
        .collect();
    let _ = &mut fixed;
    struct LEdge {
        source: usize,
        target: usize,
        length: f64,
    }
    let mut edges: Vec<LEdge> = Vec::new();
    for &ge in &comp.edges {
        let e = &fg.edges[ge];
        let (Some(&s), Some(&t)) = (local_of.get(&e.source), local_of.get(&e.target)) else {
            continue;
        };
        let edge_len = edge_attr_f64(
            g,
            e.orig_edge,
            "elk.stress.desiredEdgeLength",
            opts.desired_edge_length,
        );
        edges.push(LEdge {
            source: s,
            target: t,
            length: edge_len,
        });
    }
    let mut connected: Vec<Vec<usize>> = vec![Vec::new(); m];
    for (ei, e) in edges.iter().enumerate() {
        connected[e.source].push(ei);
        connected[e.target].push(ei);
    }
    let max_dist = f64::from(i32::MAX);
    let mut apsp = vec![vec![0.0f64; m]; m];
    for source in 0..m {
        let mut dist = vec![max_dist; m];
        let mut marked = vec![false; m];
        dist[source] = 0.0;
        let mut done = 0usize;
        while done < m {
            let mut best: Option<usize> = None;
            let mut best_d = f64::INFINITY;
            for i in 0..m {
                if !marked[i] && dist[i] < best_d {
                    best_d = dist[i];
                    best = Some(i);
                }
            }
            let Some(node) = best else { break };
            marked[node] = true;
            done += 1;
            for &ei in &connected[node] {
                let e = &edges[ei];
                let other = if e.source == node { e.target } else { e.source };
                if marked[other] {
                    continue;
                }
                let candidate = dist[node] + e.length;
                if candidate < dist[other] {
                    dist[other] = candidate;
                }
            }
        }
        apsp[source] = dist;
    }
    let mut w = vec![vec![0.0f64; m]; m];
    for i in 0..m {
        for j in 0..m {
            let d = apsp[i][j];
            w[i][j] = 1.0 / (d * d);
        }
    }
    let compute_stress = |pos: &[V2]| -> f64 {
        let mut stress = 0.0f64;
        for i in 0..m {
            for j in (i + 1)..m {
                let displacement = stress_distance(pos[i], pos[j]) - apsp[i][j];
                let weighted = w[i][j] * displacement;
                let term = weighted * displacement;
                stress += term;
            }
        }
        stress
    };
    let compute_new = |pos: &[V2], node: usize| -> V2 {
        let mut weight_sum = 0.0f64;
        let mut x_disp = 0.0f64;
        let mut y_disp = 0.0f64;
        for other in 0..m {
            if node == other {
                continue;
            }
            let weight = w[node][other];
            weight_sum += weight;
            let dist = stress_distance(pos[node], pos[other]);
            if dist > 0.0 && opts.dimension != "Y" {
                let xdiff = pos[node].x - pos[other].x;
                let xscaled = apsp[node][other] * xdiff;
                let xtarget = pos[other].x + xscaled / dist;
                x_disp += weight * xtarget;
            }
            if dist > 0.0 && opts.dimension != "X" {
                let ydiff = pos[node].y - pos[other].y;
                let yscaled = apsp[node][other] * ydiff;
                let ytarget = pos[other].y + yscaled / dist;
                y_disp += weight * ytarget;
            }
        }
        if weight_sum == 0.0 {
            return pos[node];
        }
        match opts.dimension.as_str() {
            "X" => V2::new(x_disp / weight_sum, pos[node].y),
            "Y" => V2::new(pos[node].x, y_disp / weight_sum),
            _ => V2::new(x_disp / weight_sum, y_disp / weight_sum),
        }
    };
    let mut count: i64 = 0;
    let mut previous_stress = compute_stress(&pos);
    let mut current_stress = f64::INFINITY;
    loop {
        if count > 0 {
            previous_stress = current_stress;
        }
        for node in 0..m {
            if node_attr_bool(g, nlist[comp.nodes[node]], "elk.stress.fixed", opts.fixed) {
                continue;
            }
            pos[node] = compute_new(&pos, node);
        }
        current_stress = compute_stress(&pos);
        let done = previous_stress == 0.0
            || (previous_stress - current_stress) / previous_stress < opts.epsilon
            || count >= opts.iteration_limit;
        count += 1;
        if done {
            break;
        }
    }
    for (li, &ni) in comp.nodes.iter().enumerate() {
        fg.nodes[ni].center = pos[li];
    }
}

pub(crate) fn solve_stress(
    g: &Graph,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    if nlist.is_empty() {
        return Ok(());
    }
    let opts = parse_force_options(g, ANCHOR_STRESS)?;
    let stress_opts = parse_stress_options(g)?;
    // ELK stress starts with the exact force provider initial layout.
    let mut fg = build_fgraph(g, nlist, &opts, None);
    execute_force(&mut fg);
    let centers: Vec<V2> = fg.nodes.iter().map(|n| n.center).collect();
    let mut sfg = build_fgraph(g, nlist, &opts, Some(&centers));
    let components = split_fgraph(&sfg, sfg.opts.separate);
    for comp in &components {
        if comp.nodes.len() <= 1 {
            continue;
        }
        run_majorization(&mut sfg, comp, g, nlist, &stress_opts);
        for &ge in &comp.edges {
            for li in sfg.edges[ge].labels.clone() {
                refresh_label(&mut sfg, li);
            }
        }
    }
    recombine(&mut sfg, &components);
    apply_fgraph_layout(g, nlist, &sfg, pos_by_id, true, ctx);
    Ok(())
}
