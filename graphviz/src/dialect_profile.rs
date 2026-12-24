//! Shared dialect rendering profiles (T-130/T-131/T-132).
//!
//! A profile bundles the font-metric backend, default theme tokens, shape
//! vocabulary and layout-engine preference used by the shared
//! `diagram -> layout -> draw` lowering.  Font advances are embedded tables
//! extracted from the profile fonts, so measurement is deterministic and
//! available on wasm without system fonts or external crates.

use crate::common::font_tables::*;
use crate::gvc::Engine;
use drawing_ir::text_metrics::{FontSpec, TextMeasurement, TextMetrics};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialectProfile {
    #[default]
    Graphviz,
    D2,
    Mermaid,
    PlantUml,
}

impl DialectProfile {
    pub fn for_frontend(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "d2" | "d2lang" | "d2-lang" => DialectProfile::D2,
            "mermaid" | "mmd" => DialectProfile::Mermaid,
            "plantuml" | "puml" => DialectProfile::PlantUml,
            _ => DialectProfile::Graphviz,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DialectProfile::Graphviz => "graphviz",
            DialectProfile::D2 => "d2",
            DialectProfile::Mermaid => "mermaid",
            DialectProfile::PlantUml => "plantuml",
        }
    }

    pub fn theme(self) -> DialectTheme {
        match self {
            DialectProfile::Graphviz => DialectTheme {
                font_family: crate::common::text_metrics::DEFAULT_FONT_FAMILY,
                font_size: 12.0,
                fill: "#ffffff",
                stroke: "#000000",
                stroke_width: 1.0,
                text_color: "#111111",
                edge_color: "#333333",
                background: "#ffffff",
                node_shape: "rect",
                text_bold: false,
            },
            DialectProfile::D2 => DialectTheme {
                font_family: "Source Sans Pro",
                font_size: 16.0,
                fill: "#F7F8FE",
                stroke: "#0D32B2",
                stroke_width: 2.0,
                text_color: "#0A0F25",
                edge_color: "#0D32B2",
                background: "#FFFFFF",
                node_shape: "rect",
                text_bold: true,
            },
            DialectProfile::Mermaid => DialectTheme {
                font_family: "trebuchet ms",
                font_size: 16.0,
                fill: "#ECECFF",
                stroke: "#9370DB",
                stroke_width: 1.0,
                text_color: "#333333",
                edge_color: "#333333",
                background: "#FFFFFF",
                node_shape: "rect",
                text_bold: false,
            },
            DialectProfile::PlantUml => DialectTheme {
                font_family: "sans-serif",
                font_size: 12.0,
                fill: "#F1F1F1",
                stroke: "#181818",
                stroke_width: 0.5,
                text_color: "#000000",
                edge_color: "#181818",
                background: "#FFFFFF",
                node_shape: "rect",
                text_bold: false,
            },
        }
    }

    pub fn metrics(self) -> DialectTextMetrics {
        DialectTextMetrics { profile: self }
    }

    pub fn engine(self) -> Option<Engine> {
        let names: &[&str] = match self {
            DialectProfile::Graphviz => &[
                "dot",
                "neato",
                "fdp",
                "sfdp",
                "twopi",
                "circo",
                "osage",
                "patchwork",
                "layered",
                "elk-layered",
            ],
            DialectProfile::D2 | DialectProfile::Mermaid => &[
                "dagre",
                "tala",
                "layered",
                "elk-layered",
                "dot",
                "neato",
                "fdp",
                "sfdp",
                "twopi",
                "circo",
                "osage",
                "patchwork",
            ],
            DialectProfile::PlantUml => &[
                "dot",
                "dagre",
                "tala",
                "layered",
                "elk-layered",
                "neato",
                "fdp",
            ],
        };
        names.iter().find_map(|name| Engine::parse(name))
    }

    pub fn node_shape(self, raw: &str) -> &'static str {
        let token = raw.trim().to_ascii_lowercase();
        let mapped = match self {
            DialectProfile::Mermaid => match token.as_str() {
                "stadium" | "pill" => Some("roundrect"),
                "doublecircle" => Some("circle"),
                "rhombus" => Some("diamond"),
                _ => None,
            },
            DialectProfile::D2 => match token.as_str() {
                "oval" => Some("ellipse"),
                "stored_data" | "sql-table" => Some("rect"),
                _ => None,
            },
            DialectProfile::PlantUml => match token.as_str() {
                "diamond" => Some("hexagon"),
                _ => None,
            },
            DialectProfile::Graphviz => None,
        };
        if let Some(shape) = mapped {
            return shape;
        }
        match token.as_str() {
            "circle" => "circle",
            "ellipse" | "oval" => "ellipse",
            "diamond" | "rhombus" => "diamond",
            "hexagon" => "hexagon",
            "triangle" => "triangle",
            "octagon" => "octagon",
            "polygon" => "polygon",
            "polyline" => "polyline",
            "line" => "line",
            "path" => "path",
            "roundrect" | "roundrectangle" | "rounded" | "roundedrect" => "roundrect",
            _ => "rect",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialectTheme {
    pub font_family: &'static str,
    pub font_size: f64,
    pub fill: &'static str,
    pub stroke: &'static str,
    pub stroke_width: f64,
    pub text_color: &'static str,
    pub edge_color: &'static str,
    pub background: &'static str,
    pub node_shape: &'static str,
    pub text_bold: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DialectTextMetrics {
    profile: DialectProfile,
}

struct FontTable {
    advances: &'static [u16; LATIN_LEN],
    upem: u16,
    ascent: u16,
    descent: u16,
}

fn ft(advances: &'static [u16; LATIN_LEN], upem: u16, ascent: u16, descent: u16) -> FontTable {
    FontTable {
        advances,
        upem,
        ascent,
        descent,
    }
}

fn table_for_source(family: &str, bold: bool, italic: bool) -> FontTable {
    let lower = family.trim().to_ascii_lowercase();
    let code = lower.contains("code") || lower.contains("mono") || lower.contains("courier");
    match (code, bold, italic) {
        (false, false, false) => ft(
            &SOURCE_SANS_REGULAR,
            SOURCE_SANS_REGULAR_UPEM,
            SOURCE_SANS_REGULAR_ASCENT,
            SOURCE_SANS_REGULAR_DESCENT,
        ),
        (false, true, false) => ft(
            &SOURCE_SANS_BOLD,
            SOURCE_SANS_BOLD_UPEM,
            SOURCE_SANS_BOLD_ASCENT,
            SOURCE_SANS_BOLD_DESCENT,
        ),
        (false, false, true) => ft(
            &SOURCE_SANS_ITALIC,
            SOURCE_SANS_ITALIC_UPEM,
            SOURCE_SANS_ITALIC_ASCENT,
            SOURCE_SANS_ITALIC_DESCENT,
        ),
        (false, true, true) => ft(
            &SOURCE_SANS_BOLD,
            SOURCE_SANS_BOLD_UPEM,
            SOURCE_SANS_BOLD_ASCENT,
            SOURCE_SANS_BOLD_DESCENT,
        ),
        (true, false, false) => ft(
            &SOURCE_CODE_REGULAR,
            SOURCE_CODE_REGULAR_UPEM,
            SOURCE_CODE_REGULAR_ASCENT,
            SOURCE_CODE_REGULAR_DESCENT,
        ),
        (true, true, false) => ft(
            &SOURCE_CODE_BOLD,
            SOURCE_CODE_BOLD_UPEM,
            SOURCE_CODE_BOLD_ASCENT,
            SOURCE_CODE_BOLD_DESCENT,
        ),
        (true, false, true) => ft(
            &SOURCE_CODE_ITALIC,
            SOURCE_CODE_ITALIC_UPEM,
            SOURCE_CODE_ITALIC_ASCENT,
            SOURCE_CODE_ITALIC_DESCENT,
        ),
        (true, true, true) => ft(
            &SOURCE_CODE_BOLD,
            SOURCE_CODE_BOLD_UPEM,
            SOURCE_CODE_BOLD_ASCENT,
            SOURCE_CODE_BOLD_DESCENT,
        ),
    }
}

fn table_for_dejavu(family: &str, bold: bool, italic: bool) -> FontTable {
    let lower = family.trim().to_ascii_lowercase();
    let serif = lower.contains("serif") && !lower.contains("sans") && !lower.contains("mono");
    let mono = lower.contains("mono") || lower == "courier";
    match (serif, mono, bold, italic) {
        (false, false, false, false) => ft(
            &DEJAVU_SANS_REGULAR,
            DEJAVU_SANS_REGULAR_UPEM,
            DEJAVU_SANS_REGULAR_ASCENT,
            DEJAVU_SANS_REGULAR_DESCENT,
        ),
        (false, false, true, false) => ft(
            &DEJAVU_SANS_BOLD,
            DEJAVU_SANS_BOLD_UPEM,
            DEJAVU_SANS_BOLD_ASCENT,
            DEJAVU_SANS_BOLD_DESCENT,
        ),
        (false, false, false, true) => ft(
            &DEJAVU_SANS_ITALIC,
            DEJAVU_SANS_ITALIC_UPEM,
            DEJAVU_SANS_ITALIC_ASCENT,
            DEJAVU_SANS_ITALIC_DESCENT,
        ),
        (false, false, true, true) => ft(
            &DEJAVU_SANS_BOLD_ITALIC,
            DEJAVU_SANS_BOLD_ITALIC_UPEM,
            DEJAVU_SANS_BOLD_ITALIC_ASCENT,
            DEJAVU_SANS_BOLD_ITALIC_DESCENT,
        ),
        (true, false, false, false) => ft(
            &DEJAVU_SERIF_REGULAR,
            DEJAVU_SERIF_REGULAR_UPEM,
            DEJAVU_SERIF_REGULAR_ASCENT,
            DEJAVU_SERIF_REGULAR_DESCENT,
        ),
        (true, false, true, false) => ft(
            &DEJAVU_SERIF_BOLD,
            DEJAVU_SERIF_BOLD_UPEM,
            DEJAVU_SERIF_BOLD_ASCENT,
            DEJAVU_SERIF_BOLD_DESCENT,
        ),
        (true, false, false, true) => ft(
            &DEJAVU_SERIF_ITALIC,
            DEJAVU_SERIF_ITALIC_UPEM,
            DEJAVU_SERIF_ITALIC_ASCENT,
            DEJAVU_SERIF_ITALIC_DESCENT,
        ),
        (true, false, true, true) => ft(
            &DEJAVU_SERIF_BOLD_ITALIC,
            DEJAVU_SERIF_BOLD_ITALIC_UPEM,
            DEJAVU_SERIF_BOLD_ITALIC_ASCENT,
            DEJAVU_SERIF_BOLD_ITALIC_DESCENT,
        ),
        (false, true, false, false) => ft(
            &DEJAVU_MONO_REGULAR,
            DEJAVU_MONO_REGULAR_UPEM,
            DEJAVU_MONO_REGULAR_ASCENT,
            DEJAVU_MONO_REGULAR_DESCENT,
        ),
        (false, true, true, false) => ft(
            &DEJAVU_MONO_BOLD,
            DEJAVU_MONO_BOLD_UPEM,
            DEJAVU_MONO_BOLD_ASCENT,
            DEJAVU_MONO_BOLD_DESCENT,
        ),
        (false, true, false, true) => ft(
            &DEJAVU_MONO_ITALIC,
            DEJAVU_MONO_ITALIC_UPEM,
            DEJAVU_MONO_ITALIC_ASCENT,
            DEJAVU_MONO_ITALIC_DESCENT,
        ),
        (false, true, true, true) => ft(
            &DEJAVU_MONO_BOLD_ITALIC,
            DEJAVU_MONO_BOLD_ITALIC_UPEM,
            DEJAVU_MONO_BOLD_ITALIC_ASCENT,
            DEJAVU_MONO_BOLD_ITALIC_DESCENT,
        ),
        _ => ft(
            &DEJAVU_SANS_REGULAR,
            DEJAVU_SANS_REGULAR_UPEM,
            DEJAVU_SANS_REGULAR_ASCENT,
            DEJAVU_SANS_REGULAR_DESCENT,
        ),
    }
}

impl DialectTextMetrics {
    pub fn measure_with_family(
        &self,
        text: &str,
        family: &str,
        size: f64,
        bold: bool,
        italic: bool,
    ) -> TextMeasurement {
        let table = match self.profile {
            DialectProfile::D2 => table_for_source(family, bold, italic),
            DialectProfile::Mermaid => table_for_dejavu("DejaVu Sans", bold, italic),
            DialectProfile::PlantUml | DialectProfile::Graphviz => {
                table_for_dejavu(family, bold, italic)
            }
        };
        let scale = size / table.upem as f64;
        let space_units = table.advances[0] as f64;
        let mut width = 0.0;
        for ch in text.chars() {
            let cp = ch as u32;
            let units = if (LATIN_BASE..LATIN_BASE + LATIN_LEN as u32).contains(&cp) {
                table.advances[(cp - LATIN_BASE) as usize] as f64
            } else if ch == '\t' {
                space_units * 4.0
            } else if cp < 0x20 {
                0.0
            } else {
                table.upem as f64 * 0.6
            };
            width += units * scale;
        }
        let ascent = table.ascent as f64 * scale;
        let descent = table.descent as f64 * scale;
        let height = ascent + descent;
        TextMeasurement {
            width,
            height,
            ascent,
            baseline_offset: ascent - height / 2.0,
        }
    }
}

impl TextMetrics for DialectTextMetrics {
    fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement {
        if self.profile == DialectProfile::Graphviz {
            return crate::common::text_metrics::GraphvizTextMetrics.measure(text, font);
        }
        self.measure_with_family(
            text,
            &font.family,
            font.normalized_size(),
            font.bold,
            font.italic,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dejavu_advance_tables_match_profile_fonts() {
        let sans = DialectProfile::PlantUml.metrics().measure_with_family(
            "foo1",
            "SansSerif",
            12.0,
            false,
            false,
        );
        assert_eq!(sans.width, 26.54296875);
        let bold_w = DialectProfile::PlantUml.metrics().measure_with_family(
            "W",
            "SansSerif",
            12.0,
            true,
            false,
        );
        let plain_w = DialectProfile::PlantUml.metrics().measure_with_family(
            "W",
            "SansSerif",
            12.0,
            false,
            false,
        );
        assert_ne!(bold_w.width, plain_w.width);
        let mono = DialectProfile::PlantUml.metrics().measure_with_family(
            "E\u{a0}=\u{a0}mc^2",
            "Monospaced",
            14.0,
            false,
            false,
        );
        assert_eq!(mono.width, 67.4296875);
        assert_eq!(mono.height, 16.296875);
        assert_eq!(mono.ascent, 12.9951171875);
    }

    #[test]
    fn d2_source_sans_metrics_are_finite_and_distinct() {
        let metrics = DialectProfile::D2.metrics();
        let regular = metrics.measure_with_family("Hello", "Source Sans Pro", 16.0, false, false);
        let bold = metrics.measure_with_family("Hello", "Source Sans Pro", 16.0, true, false);
        assert!(regular.width > 0.0 && regular.height > 0.0);
        assert_ne!(regular.width, bold.width);
        assert!(
            metrics
                .measure_with_family("x = 1", "Source Code Pro", 14.0, false, false)
                .width
                .is_finite()
        );
    }

    #[test]
    fn profiles_map_shapes_themes_and_frontends() {
        assert_eq!(DialectProfile::for_frontend("D2Lang"), DialectProfile::D2);
        assert_eq!(
            DialectProfile::for_frontend("mermaid"),
            DialectProfile::Mermaid
        );
        assert_eq!(
            DialectProfile::for_frontend("plantuml"),
            DialectProfile::PlantUml
        );
        assert_eq!(DialectProfile::D2.node_shape("circle"), "circle");
        assert_eq!(DialectProfile::Mermaid.node_shape("stadium"), "roundrect");
        assert_eq!(DialectProfile::PlantUml.theme().stroke_width, 0.5);
        assert_eq!(DialectProfile::D2.theme().font_family, "Source Sans Pro");
    }
}
