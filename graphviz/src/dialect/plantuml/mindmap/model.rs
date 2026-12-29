#![allow(dead_code)]
//! Mindmap diagram intermediate representation.

/// A single node in the mindmap tree.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapNode {
    /// Display text (may contain `\n` for line breaks).
    pub text: String,
    /// Nesting level (1 = root).
    pub level: usize,
    /// Child nodes.
    pub children: Vec<MindmapNode>,
}

/// A note annotation on the mindmap diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapNote {
    pub text: String,
    pub position: String,
}

/// Top-level mindmap diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapDiagram {
    /// The root node of the mindmap tree.
    pub root: MindmapNode,
    pub notes: Vec<MindmapNote>,
    /// Caption text displayed below the diagram.
    pub caption: Option<String>,
}

impl MindmapNode {
    /// Create a new node with the given text and level.
    pub fn new(text: &str, level: usize) -> Self {
        Self {
            text: text.to_string(),
            level,
            children: Vec::new(),
        }
    }

    /// Return the text split by embedded `\n` sequences.
    pub fn text_lines(&self) -> Vec<&str> {
        self.text
            .split("\\n")
            .flat_map(|s| s.split(super::NEWLINE_CHAR))
            .map(str::trim)
            .collect()
    }

    /// Total number of descendant nodes (including self).
    pub fn descendant_count(&self) -> usize {
        1 + self
            .children
            .iter()
            .map(MindmapNode::descendant_count)
            .sum::<usize>()
    }

    /// Maximum depth from this node (1 for a leaf).
    pub fn depth(&self) -> usize {
        if self.children.is_empty() {
            1
        } else {
            1 + self
                .children
                .iter()
                .map(MindmapNode::depth)
                .max()
                .unwrap_or(0)
        }
    }
}
