//! graphviz-rs web component (wasm-bindgen placeholder).
//!
//! Real rendering bindings land in Task 16; this placeholder only proves the
//! crate builds for both native and `wasm32-unknown-unknown` targets.

use wasm_bindgen::prelude::*;

/// Returns the ported Graphviz version (placeholder API).
#[wasm_bindgen]
pub fn version() -> String {
    graphviz::VERSION.to_string()
}
