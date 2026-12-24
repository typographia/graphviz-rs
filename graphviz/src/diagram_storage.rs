//! Chunk-backed diagram storage adapter for the cgraph `Graph` (T-014/T-031).
//!
//! The parser attaches a [`DiagramChunk`] to every successfully parsed graph;
//! attribute tables then read from the chunk through a small overlay and
//! runtime writes (layout engine defaults/snapshots) stay in the overlay.
//! Publishing after layout encodes the overlay back into a fresh chunk so the
//! IR artifacts carry the post-layout attribute state without a blob sidecar.

use crate::cdt::Dict;
use crate::cgraph::model::{
    AttrList, AttrLists, DiagramChunkCell, Edge, Graph, GraphKind, NodeId, ParseEvent,
};
use crate::graph_view::GraphFacade;
use drawing_ir::diagram_chunk::{
    AttrTableWriter, DiagramChunk, DiagramChunkBuilder, DiagramChunkError, DiagramEvent,
    GraphRecord,
};
use std::sync::Arc;

fn fill_attrs(attrs: &AttrList, writer: &mut AttrTableWriter<'_>) -> Result<(), DiagramChunkError> {
    attrs.try_for_each(|key, value, print, html| writer.row(key, value, print, html))
}

fn kind_u8(kind: GraphKind) -> u8 {
    match kind {
        GraphKind::Digraph => 0,
        GraphKind::Graph => 1,
    }
}

fn kind_from_u8(kind: u8) -> Result<GraphKind, DiagramChunkError> {
    match kind {
        0 => Ok(GraphKind::Digraph),
        1 => Ok(GraphKind::Graph),
        other => Err(DiagramChunkError::InvalidGraphKind(other)),
    }
}

fn encode_graph_node(
    graph: &Graph,
    parent: Option<u32>,
    builder: &mut DiagramChunkBuilder,
) -> Result<u32, DiagramChunkError> {
    let dict_start = builder.dict_rows();
    for (key, id) in graph.nodes.iter() {
        builder.push_dict_entry(
            key,
            u32::try_from(*id).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
        )?;
    }
    let dict_count = builder.dict_rows() - dict_start;

    let event_start = builder.event_rows();
    for event in &graph.parse_events {
        builder.push_event(match *event {
            ParseEvent::GraphOpen => DiagramEvent::GraphOpen,
            ParseEvent::SubgraphOpen => DiagramEvent::SubgraphOpen,
            ParseEvent::Node(id) => DiagramEvent::Node(
                u32::try_from(id).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
            ),
        })?;
    }
    let event_count = builder.event_rows() - event_start;

    let cmd_start = builder.cmd_rows();
    for (name, value) in &graph.cmd_graph_attrs {
        builder.push_cmd_attr(name, value)?;
    }
    let cmd_count = builder.cmd_rows() - cmd_start;

    let edge_start = builder.edge_rows();
    for edge in &graph.edges {
        builder.push_edge_with(
            u32::try_from(edge.tail).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
            u32::try_from(edge.head).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
            &edge.key,
            |writer| fill_attrs(&edge.attrs, writer),
        )?;
    }
    let edge_count = builder.edge_rows() - edge_start;

    let graph_attrs =
        builder.add_attr_table_with(|writer| fill_attrs(&graph.attrs.graph, writer))?;
    let node_attrs = builder.add_attr_table_with(|writer| fill_attrs(&graph.attrs.node, writer))?;
    let edge_attrs = builder.add_attr_table_with(|writer| fill_attrs(&graph.attrs.edge, writer))?;
    let own_attrs = builder.add_attr_table_with(|writer| fill_attrs(&graph.attrs.own, writer))?;

    let index = builder.push_graph(&GraphRecord {
        parent,
        kind: kind_u8(graph.kind),
        name: &graph.name,
        name_html: graph.name_html,
        strict: graph.strict,
        seq: graph.seq,
        anon_seq: graph.anon_seq,
        graph_seq: graph.graph_seq,
        graph_attrs,
        node_attrs,
        edge_attrs,
        own_attrs,
        event_start,
        event_count,
        cmd_start,
        cmd_count,
        dict_start,
        dict_count,
        edge_start,
        edge_count,
    })?;
    for subgraph in &graph.subgraphs {
        encode_graph_node(subgraph, Some(index), builder)?;
    }
    Ok(index)
}

pub fn graph_to_diagram_chunk(graph: &Graph) -> Result<DiagramChunk, DiagramChunkError> {
    crate::ir_path::note_diagram_chunk_export();
    let mut builder = DiagramChunkBuilder::new();
    for (id, node) in graph.iter_nodes() {
        let index = builder.push_node_with(&node.name, node.html, |writer| {
            fill_attrs(&node.attrs, writer)
        })?;
        if index as usize != id {
            return Err(DiagramChunkError::CountMismatch {
                what: "node table",
                expected: id as u32,
                actual: index,
            });
        }
    }
    encode_graph_node(graph, None, &mut builder)?;
    builder.finish()
}

struct StagedGraphAttrs {
    edges: Vec<AttrList>,
    tables: [AttrList; 4],
    subgraphs: Vec<StagedGraphAttrs>,
}

fn encode_parsed_nodes(
    graph: &Graph,
    builder: &mut DiagramChunkBuilder,
    cell: &Arc<DiagramChunkCell>,
) -> Result<Vec<AttrList>, DiagramChunkError> {
    let mut staged = Vec::with_capacity(graph.n_nodes());
    for (id, node) in graph.iter_nodes() {
        let range = builder.add_attr_table_ranged_with(|writer| fill_attrs(&node.attrs, writer))?;
        let index = builder.push_node_with_table(&node.name, node.html, range.table)?;
        if index as usize != id {
            return Err(DiagramChunkError::CountMismatch {
                what: "node table",
                expected: id as u32,
                actual: index,
            });
        }
        staged.push(AttrList::from_pending(
            cell.clone(),
            range.start,
            range.count,
        ));
    }
    Ok(staged)
}

fn encode_parsed_graph_node(
    graph: &Graph,
    parent: Option<u32>,
    builder: &mut DiagramChunkBuilder,
    cell: &Arc<DiagramChunkCell>,
) -> Result<(u32, StagedGraphAttrs), DiagramChunkError> {
    let dict_start = builder.dict_rows();
    for (key, id) in graph.nodes.iter() {
        builder.push_dict_entry(
            key,
            u32::try_from(*id).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
        )?;
    }
    let dict_count = builder.dict_rows() - dict_start;

    let event_start = builder.event_rows();
    for event in &graph.parse_events {
        builder.push_event(match *event {
            ParseEvent::GraphOpen => DiagramEvent::GraphOpen,
            ParseEvent::SubgraphOpen => DiagramEvent::SubgraphOpen,
            ParseEvent::Node(id) => DiagramEvent::Node(
                u32::try_from(id).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
            ),
        })?;
    }
    let event_count = builder.event_rows() - event_start;

    let cmd_start = builder.cmd_rows();
    for (name, value) in &graph.cmd_graph_attrs {
        builder.push_cmd_attr(name, value)?;
    }
    let cmd_count = builder.cmd_rows() - cmd_start;

    let edge_start = builder.edge_rows();
    let mut staged_edges = Vec::with_capacity(graph.edges.len());
    for edge in &graph.edges {
        let range = builder.add_attr_table_ranged_with(|writer| fill_attrs(&edge.attrs, writer))?;
        builder.push_edge_with_table(
            u32::try_from(edge.tail).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
            u32::try_from(edge.head).map_err(|_| DiagramChunkError::InvalidAttrOrder)?,
            &edge.key,
            range.table,
        )?;
        staged_edges.push(AttrList::from_pending(
            cell.clone(),
            range.start,
            range.count,
        ));
    }
    let edge_count = builder.edge_rows() - edge_start;

    let graph_range =
        builder.add_attr_table_ranged_with(|writer| fill_attrs(&graph.attrs.graph, writer))?;
    let node_range =
        builder.add_attr_table_ranged_with(|writer| fill_attrs(&graph.attrs.node, writer))?;
    let edge_range =
        builder.add_attr_table_ranged_with(|writer| fill_attrs(&graph.attrs.edge, writer))?;
    let own_range =
        builder.add_attr_table_ranged_with(|writer| fill_attrs(&graph.attrs.own, writer))?;
    let staged_tables = [
        AttrList::from_pending(cell.clone(), graph_range.start, graph_range.count),
        AttrList::from_pending(cell.clone(), node_range.start, node_range.count),
        AttrList::from_pending(cell.clone(), edge_range.start, edge_range.count),
        AttrList::from_pending(cell.clone(), own_range.start, own_range.count),
    ];

    let index = builder.push_graph(&GraphRecord {
        parent,
        kind: kind_u8(graph.kind),
        name: &graph.name,
        name_html: graph.name_html,
        strict: graph.strict,
        seq: graph.seq,
        anon_seq: graph.anon_seq,
        graph_seq: graph.graph_seq,
        graph_attrs: graph_range.table,
        node_attrs: node_range.table,
        edge_attrs: edge_range.table,
        own_attrs: own_range.table,
        event_start,
        event_count,
        cmd_start,
        cmd_count,
        dict_start,
        dict_count,
        edge_start,
        edge_count,
    })?;
    let mut staged_subgraphs = Vec::with_capacity(graph.subgraphs.len());
    for subgraph in &graph.subgraphs {
        let (_, staged) = encode_parsed_graph_node(subgraph, Some(index), builder, cell)?;
        staged_subgraphs.push(staged);
    }
    Ok((
        index,
        StagedGraphAttrs {
            edges: staged_edges,
            tables: staged_tables,
            subgraphs: staged_subgraphs,
        },
    ))
}

fn apply_staged_graph_attrs(graph: &mut Graph, staged: StagedGraphAttrs) {
    for (edge, attrs) in graph.edges.iter_mut().zip(staged.edges) {
        edge.attrs = attrs;
    }
    let [graph_attrs, node_attrs, edge_attrs, own_attrs] = staged.tables;
    graph.attrs.graph = graph_attrs;
    graph.attrs.node = node_attrs;
    graph.attrs.edge = edge_attrs;
    graph.attrs.own = own_attrs;
    for (subgraph, staged_sub) in graph.subgraphs.iter_mut().zip(staged.subgraphs) {
        apply_staged_graph_attrs(subgraph, staged_sub);
    }
}

fn publish_parsed_diagram(graph: &mut Graph) -> Result<(), DiagramChunkError> {
    let mut builder = DiagramChunkBuilder::new();
    let cell = Arc::new(DiagramChunkCell::new());
    let staged_nodes = encode_parsed_nodes(graph, &mut builder, &cell)?;
    let (_, staged_root) = encode_parsed_graph_node(graph, None, &mut builder, &cell)?;
    let chunk = Arc::new(builder.finish()?);
    cell.publish(chunk);
    for (id, attrs) in staged_nodes.into_iter().enumerate() {
        graph.node_mut(id).attrs = attrs;
    }
    apply_staged_graph_attrs(graph, staged_root);
    Ok(())
}

fn attach_graph(
    graph: &mut Graph,
    chunk: &Arc<DiagramChunk>,
    next: &mut u32,
) -> Result<(), DiagramChunkError> {
    let index = *next;
    *next += 1;
    let record = chunk.graph(index)?;
    if record.edge_count as usize != graph.edges.len() {
        return Err(DiagramChunkError::CountMismatch {
            what: "graph edges",
            expected: record.edge_count,
            actual: graph.edges.len() as u32,
        });
    }
    graph.attrs.graph = AttrList::from_chunk(chunk.clone(), record.graph_attrs)?;
    graph.attrs.node = AttrList::from_chunk(chunk.clone(), record.node_attrs)?;
    graph.attrs.edge = AttrList::from_chunk(chunk.clone(), record.edge_attrs)?;
    graph.attrs.own = AttrList::from_chunk(chunk.clone(), record.own_attrs)?;
    for (local, edge) in graph.edges.iter_mut().enumerate() {
        let edge_record = chunk.edge(record.edge_start + local as u32)?;
        edge.attrs = AttrList::from_chunk(chunk.clone(), edge_record.attrs)?;
    }
    for subgraph in &mut graph.subgraphs {
        attach_graph(subgraph, chunk, next)?;
    }
    Ok(())
}

fn check_graph_match(
    graph: &Graph,
    chunk: &DiagramChunk,
    next: &mut u32,
    parent: Option<u32>,
) -> Result<(), DiagramChunkError> {
    let index = *next;
    *next += 1;
    let record = chunk.graph(index)?;
    if record.parent != parent {
        return Err(DiagramChunkError::CountMismatch {
            what: "graph parent",
            expected: parent.unwrap_or(u32::MAX),
            actual: record.parent.unwrap_or(u32::MAX),
        });
    }
    if record.name != graph.name
        || record.name_html != graph.name_html
        || record.kind != kind_u8(graph.kind)
        || record.strict != graph.strict
        || record.seq != graph.seq
        || record.anon_seq != graph.anon_seq
        || record.graph_seq != graph.graph_seq
    {
        return Err(DiagramChunkError::CountMismatch {
            what: "graph header",
            expected: index,
            actual: index,
        });
    }
    if record.edge_count as usize != graph.edges.len() {
        return Err(DiagramChunkError::CountMismatch {
            what: "graph edges",
            expected: record.edge_count,
            actual: graph.edges.len() as u32,
        });
    }
    for (local, edge) in graph.edges.iter().enumerate() {
        let edge_record = chunk.edge(record.edge_start + local as u32)?;
        if edge_record.tail != edge.tail as u32
            || edge_record.head != edge.head as u32
            || edge_record.key != edge.key
        {
            return Err(DiagramChunkError::CountMismatch {
                what: "graph edge",
                expected: local as u32,
                actual: local as u32,
            });
        }
    }
    let mut dict_len = 0usize;
    for (id, &node) in graph.nodes.iter() {
        let (key, node_id) = chunk.dict_entry(record.dict_start + dict_len as u32)?;
        if key != id || node_id != node as u32 {
            return Err(DiagramChunkError::CountMismatch {
                what: "graph dict",
                expected: dict_len as u32,
                actual: dict_len as u32,
            });
        }
        dict_len += 1;
    }
    if dict_len as u32 != record.dict_count {
        return Err(DiagramChunkError::CountMismatch {
            what: "graph dict",
            expected: record.dict_count,
            actual: dict_len as u32,
        });
    }
    for subgraph in &graph.subgraphs {
        check_graph_match(subgraph, chunk, next, Some(index))?;
    }
    Ok(())
}

fn attach_diagram_chunk_impl(
    graph: &mut Graph,
    chunk: Arc<DiagramChunk>,
    validate: bool,
) -> Result<(), DiagramChunkError> {
    let nodes = chunk.node_count()?;
    if nodes as usize != graph.n_nodes() {
        return Err(DiagramChunkError::CountMismatch {
            what: "nodes",
            expected: nodes,
            actual: graph.n_nodes() as u32,
        });
    }
    if validate {
        for (id, node) in graph.iter_nodes() {
            let record = chunk.node(id as u32)?;
            if record.name != node.name || record.html != node.html {
                return Err(DiagramChunkError::CountMismatch {
                    what: "node",
                    expected: id as u32,
                    actual: id as u32,
                });
            }
        }
        let mut next = 0u32;
        check_graph_match(graph, &chunk, &mut next, None)?;
        let graphs = chunk.graph_count()?;
        if next != graphs {
            return Err(DiagramChunkError::CountMismatch {
                what: "graphs",
                expected: graphs,
                actual: next,
            });
        }
    }
    for id in 0..graph.n_nodes() {
        let record = chunk.node(id as u32)?;
        graph.node_mut(id).attrs = AttrList::from_chunk(chunk.clone(), record.attrs)?;
    }
    let mut next = 0u32;
    attach_graph(graph, &chunk, &mut next)?;
    let graphs = chunk.graph_count()?;
    if next != graphs {
        return Err(DiagramChunkError::CountMismatch {
            what: "graphs",
            expected: graphs,
            actual: next,
        });
    }
    Ok(())
}

pub fn attach_diagram_chunk(
    graph: &mut Graph,
    chunk: Arc<DiagramChunk>,
) -> Result<(), DiagramChunkError> {
    attach_diagram_chunk_impl(graph, chunk, true)
}

struct ChunkGraphParts {
    edges: Vec<Edge>,
    nodes: Dict<NodeId>,
    events: Vec<ParseEvent>,
    cmd_attrs: Vec<(String, String)>,
    attrs: AttrLists,
}

fn decode_graph_parts(
    chunk: &Arc<DiagramChunk>,
    record: &drawing_ir::diagram_chunk::DiagramGraph<'_>,
) -> Result<ChunkGraphParts, DiagramChunkError> {
    if record.edge_start as usize + record.edge_count as usize > chunk.edge_count()? as usize {
        return Err(DiagramChunkError::RowOutOfRange {
            what: "edge",
            row: record.edge_start,
            count: chunk.edge_count()?,
        });
    }
    let mut edges = Vec::with_capacity(record.edge_count as usize);
    for local in 0..record.edge_count {
        let edge = chunk.edge(record.edge_start + local)?;
        edges.push(Edge {
            tail: edge.tail as NodeId,
            head: edge.head as NodeId,
            key: edge.key.to_string(),
            attrs: AttrList::from_chunk(chunk.clone(), edge.attrs)?,
        });
    }
    let mut dict_entries = Vec::with_capacity(record.dict_count as usize);
    for local in 0..record.dict_count {
        let (key, node) = chunk.dict_entry(record.dict_start + local)?;
        dict_entries.push((key.to_string(), node as NodeId));
    }
    let mut events = Vec::with_capacity(record.event_count as usize);
    for local in 0..record.event_count {
        events.push(match chunk.event(record.event_start + local)? {
            DiagramEvent::GraphOpen => ParseEvent::GraphOpen,
            DiagramEvent::SubgraphOpen => ParseEvent::SubgraphOpen,
            DiagramEvent::Node(id) => ParseEvent::Node(id as NodeId),
        });
    }
    let mut cmd_attrs = Vec::with_capacity(record.cmd_count as usize);
    for local in 0..record.cmd_count {
        let (name, value) = chunk.cmd_attr(record.cmd_start + local)?;
        cmd_attrs.push((name.to_string(), value.to_string()));
    }
    let attrs = AttrLists {
        graph: AttrList::from_chunk(chunk.clone(), record.graph_attrs)?,
        node: AttrList::from_chunk(chunk.clone(), record.node_attrs)?,
        edge: AttrList::from_chunk(chunk.clone(), record.edge_attrs)?,
        own: AttrList::from_chunk(chunk.clone(), record.own_attrs)?,
    };
    Ok(ChunkGraphParts {
        edges,
        nodes: Dict::from_ordered(dict_entries),
        events,
        cmd_attrs,
        attrs,
    })
}

pub fn graph_from_diagram_chunk(chunk: &Arc<DiagramChunk>) -> Result<Graph, DiagramChunkError> {
    crate::ir_path::note_diagram_chunk_reconstruction();
    let graph_count = chunk.graph_count()?;
    if graph_count == 0 {
        return Err(DiagramChunkError::MissingRoot);
    }
    let root_record = chunk.graph(0)?;
    if root_record.parent.is_some() {
        return Err(DiagramChunkError::InvalidParent(-1));
    }
    let root_kind = kind_from_u8(root_record.kind)?;
    let mut facade = GraphFacade::new_with_html(
        root_kind,
        root_record.name,
        root_record.name_html,
        root_record.strict,
    );

    let node_count = chunk.node_count()?;
    for index in 0..node_count {
        let record = chunk.node(index)?;
        let node_id = facade.add_node_at(&index.to_string(), &[], record.name, record.html);
        let attrs = AttrList::from_chunk(chunk.clone(), record.attrs)?;
        facade.graph_mut().node_mut(node_id).attrs = attrs;
    }

    let root_parts = decode_graph_parts(chunk, &root_record)?;
    {
        let root = facade.graph_mut();
        root.kind = root_kind;
        root.name = root_record.name.to_string();
        root.name_html = root_record.name_html;
        root.strict = root_record.strict;
        root.seq = root_record.seq;
        root.anon_seq = root_record.anon_seq;
        root.graph_seq = root_record.graph_seq;
        root.attrs = root_parts.attrs;
        root.nodes = root_parts.nodes;
        root.edges = root_parts.edges;
        root.parse_events = root_parts.events;
        root.cmd_graph_attrs = root_parts.cmd_attrs;
    }
    let mut paths: Vec<Vec<usize>> = vec![Vec::new()];
    for index in 1..graph_count {
        let record = chunk.graph(index)?;
        let parent = record.parent.ok_or(DiagramChunkError::MissingRoot)?;
        if parent >= index {
            return Err(DiagramChunkError::InvalidParent(parent as i32));
        }
        let parts = decode_graph_parts(chunk, &record)?;
        let path = facade.append_cluster_at(&paths[parent as usize], record.name, record.name_html);
        {
            let graph = facade.graph_mut().subgraph_mut(&path);
            graph.kind = kind_from_u8(record.kind)?;
            graph.name = record.name.to_string();
            graph.name_html = record.name_html;
            graph.strict = record.strict;
            graph.seq = record.seq;
            graph.anon_seq = record.anon_seq;
            graph.graph_seq = record.graph_seq;
            graph.attrs = parts.attrs;
            graph.nodes = parts.nodes;
            graph.edges = parts.edges;
            graph.parse_events = parts.events;
            graph.cmd_graph_attrs = parts.cmd_attrs;
        }
        paths.push(path);
    }
    Ok(facade.finish())
}

pub fn attach_parsed_diagram(graph: &mut Graph) -> bool {
    #[cfg(feature = "ir-stats")]
    let started = std::time::Instant::now();
    let ok = publish_parsed_diagram(graph).is_ok();
    #[cfg(feature = "ir-stats")]
    crate::ir_stats::add(
        crate::ir_stats::Phase::GraphToModule,
        started.elapsed().as_nanos() as u64,
    );
    if ok {
        crate::ir_path::note_graph_ir_projection();
        crate::ir_path::note_diagram_chunk_direct();
    }
    ok
}
