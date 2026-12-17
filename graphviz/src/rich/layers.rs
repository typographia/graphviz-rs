//! C's graph layers (emit.c:932-1188).
use crate::cgraph::model::{AttrCat, Graph, NodeId};
pub const DEFAULT_LAYERSEP: &str = ":\t ";
pub const DEFAULT_LAYERLISTSEP: &str = ",";
#[derive(Clone, Debug)]
pub struct Layers {
    pub ids: Vec<String>,
    pub num: usize,
    pub selected: Option<Vec<usize>>,
    delims: String,
    list_delims: String,
}
impl Layers {
    pub fn parse(graph: &Graph) -> Layers {
        Layers::parse_inner(graph, false)
    }
    pub fn announce(graph: &Graph) {
        let _ = Layers::parse_inner(graph, true);
    }
    fn parse_inner(graph: &Graph, warn: bool) -> Layers {
        let delims = graph
            .attr(&[], AttrCat::Graph, "layersep")
            .unwrap_or(DEFAULT_LAYERSEP)
            .to_string();
        let mut list_delims = graph
            .attr(&[], AttrCat::Graph, "layerlistsep")
            .unwrap_or(DEFAULT_LAYERLISTSEP)
            .to_string();
        if let Some(c) = delims.chars().find(|c| list_delims.contains(*c)) {
            if warn {
                crate::common::warn_stderr(&format!(
                    "The character '{c}' appears in both the layersep and layerlistsep attributes - layerlistsep ignored.\n"
                ));
            }
            list_delims.clear();
        }
        let Some(raw) = graph.attr(&[], AttrCat::Graph, "layers") else {
            return Layers {
                ids: vec![String::new()],
                num: 1,
                selected: None,
                delims,
                list_delims,
            };
        };
        let mut ids = vec![String::new()];
        ids.extend(
            raw.split(|c: char| delims.contains(c))
                .filter(|t| !t.is_empty())
                .map(str::to_string),
        );
        let num = ids.len() - 1;
        let mut layers = Layers {
            ids,
            num,
            selected: None,
            delims,
            list_delims,
        };
        if let Some(spec) = graph
            .attr(&[], AttrCat::Graph, "layerselect")
            .filter(|s| !s.is_empty())
        {
            layers.selected = layers.parse_select(spec, warn);
        }
        layers
    }
    fn parse_select(&self, spec: &str, warn: bool) -> Option<Vec<usize>> {
        let list: Vec<usize> = (1..=self.num).filter_collect(|&i| self.selected_layer(i, spec));
        if list.is_empty() {
            if warn {
                crate::common::warn_stderr(&format!(
                    "The layerselect attribute \"{spec}\" does not match any layer specifed by the layers attribute - ignored.\n"
                ));
            }
            None
        } else {
            Some(list)
        }
    }
    pub fn selected_layer(&self, layer_num: usize, spec: &str) -> bool {
        for part in spec
            .split(|c: char| self.list_delims.contains(c))
            .filter(|t| !t.is_empty())
        {
            let mut words = part
                .split(|c: char| self.delims.contains(c))
                .filter(|t| !t.is_empty());
            let Some(w0) = words.next() else { continue };
            match words.next() {
                Some(w1) => {
                    let n0 = self.layer_index(w0, 0);
                    let n1 = self.layer_index(w1, self.num as i64);
                    if n0 >= 0 || n1 >= 0 {
                        let (lo, hi) = if n0 > n1 { (n1, n0) } else { (n0, n1) };
                        if lo <= layer_num as i64 && (layer_num as i64) <= hi {
                            return true;
                        }
                    }
                }
                None => {
                    if self.layer_index(w0, layer_num as i64) == layer_num as i64 {
                        return true;
                    }
                }
            }
        }
        false
    }
    fn layer_index(&self, s: &str, all: i64) -> i64 {
        if s == "all" {
            return all;
        }
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            return s.parse::<i64>().unwrap_or(0);
        }
        for (i, id) in self.ids.iter().enumerate().skip(1) {
            if id == s {
                return i as i64;
            }
        }
        -1
    }
    pub fn physical(&self) -> usize {
        match &self.selected {
            Some(list) => list.len(),
            None => self.num,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct LayerSel<'a> {
    pub layers: &'a Layers,
    pub num: usize,
    pub layer_num: usize,
}
impl LayerSel<'_> {
    pub fn selected(&self, spec: &str) -> bool {
        self.layers.selected_layer(self.layer_num, spec)
    }
    pub fn id_prefix(&self) -> Option<String> {
        (self.layer_num > 1).then(|| {
            format!(
                "{}_",
                self.layers
                    .ids
                    .get(self.layer_num)
                    .map(String::as_str)
                    .unwrap_or("")
            )
        })
    }
}
pub fn node_in_layer(graph: &Graph, id: NodeId, sel: &LayerSel<'_>) -> bool {
    if sel.num <= 1 {
        return true;
    }
    let pn = graph.node(id).attrs.get("layer").unwrap_or("");
    if sel.selected(pn) {
        return true;
    }
    if !pn.is_empty() {
        return false;
    }
    let mut any = false;
    for e in graph.edges.iter().filter(|e| e.tail == id || e.head == id) {
        any = true;
        let pe = e.attrs.get("layer").unwrap_or("");
        if pe.is_empty() || sel.selected(pe) {
            return true;
        }
    }
    !any
}
pub fn edge_in_layer(graph: &Graph, ei: usize, sel: &LayerSel<'_>) -> bool {
    if sel.num <= 1 {
        return true;
    }
    let e = &graph.edges[ei];
    let pe = e.attrs.get("layer").unwrap_or("");
    if sel.selected(pe) {
        return true;
    }
    if !pe.is_empty() {
        return false;
    }
    for n in [e.tail, e.head] {
        let pn = graph.node(n).attrs.get("layer").unwrap_or("");
        if pn.is_empty() || sel.selected(pn) {
            return true;
        }
    }
    false
}
pub fn clust_in_layer(graph: &Graph, path: &[usize], sel: &LayerSel<'_>) -> bool {
    if sel.num <= 1 {
        return true;
    }
    let sg = graph.subgraph(path);
    let pg = graph.attr(path, AttrCat::Graph, "layer").unwrap_or("");
    if sel.selected(pg) {
        return true;
    }
    if !pg.is_empty() {
        return false;
    }
    sg.nodes
        .iter()
        .any(|(_, &id)| node_in_layer(graph, id, sel))
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub num: usize,
    pub order: Vec<usize>,
}
pub fn plan(layers: &Layers, has_layers: bool, lang: &str) -> Plan {
    let mut num = layers.num;
    let order: Vec<usize> = match &layers.selected {
        Some(list) => {
            if list.len() > 1 && !has_layers {
                warn_unsupported(lang);
                vec![list[0]]
            } else {
                list.clone()
            }
        }
        None => {
            if num > 1 && !has_layers {
                warn_unsupported(lang);
                num = 1;
            }
            (1..=num).collect_vec()
        }
    };
    Plan { num, order }
}
fn warn_unsupported(lang: &str) {
    crate::common::warn_stderr(&format!("layers not supported in {lang} output\n"));
}
use crate::common::iter::IteratorExt as _;
