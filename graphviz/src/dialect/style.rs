//! Central dialect style resolution (T-151).
//!
//! Layout plugins consume resolved [`SceneStyle`] tokens.  They must not read
//! D2/Mermaid/PlantUML style attributes or hard-code colors themselves.  This
//! resolver starts with the profile theme and applies the operation's typed
//! style dictionary (or a simple `k=v;k=v` style string).  Dialect-specific
//! configuration sources (D2 theme/classes, Mermaid CSS, PlantUML skinparam)
//! feed the same token model as they are migrated in T-152..T-154.

use crate::dialect_profile::{DialectProfile, DialectTheme};
use drawing_ir::{Attr, Operation};
use std::collections::BTreeMap;

/// Mermaid chart palette tokens consumed by the chart materializers.
pub(crate) mod mermaid_chart_colors {
    pub(crate) const C0: &str = "#333333";
    pub(crate) const C1: &str = "#ECECFF";
    pub(crate) const C2: &str = "#ffffde";
    pub(crate) const C3: &str = "hsl(304, 100%, 96.2745098039%)";
    pub(crate) const C4: &str = "hsl(124, 100%, 93.5294117647%)";
    pub(crate) const C5: &str = "hsl(176, 100%, 96.2745098039%)";
    pub(crate) const C6: &str = "hsl(-4, 100%, 93.5294117647%)";
    pub(crate) const C7: &str = "hsl(8, 100%, 96.2745098039%)";
    pub(crate) const C8: &str = "hsl(188, 100%, 93.5294117647%)";
    pub(crate) const C9: &str = "#8FBC8F";
    pub(crate) const C10: &str = "#7CFC00";
    pub(crate) const C11: &str = "#00FFFF";
    pub(crate) const C12: &str = "#20B2AA";
    pub(crate) const C13: &str = "#B0E0E6";
    pub(crate) const C14: &str = "#FFFFE0";
    pub(crate) const C15: &str = "#FFFFFF";
    pub(crate) const C16: &str = "#666666";
    pub(crate) const C17: &str = "#FFF8DC";
    pub(crate) const C18: &str = "#999999";
    pub(crate) const C19: &str = "#000000";
    pub(crate) const C20: &str = "#EEEEEE";
    pub(crate) const C21: &str = "rgba(102,102,255,0.49)";
    pub(crate) const C22: &str = "#FFF400";
    pub(crate) const C23: &str = "#bfc7ff";
    pub(crate) const C24: &str = "#ff8888";
    pub(crate) const C25: &str = "#534fbc";
    pub(crate) const C26: &str = "#d3d3d3";
    pub(crate) const C27: &str = "#808080";
    pub(crate) const C28: &str = "#ff0000";
    pub(crate) const C29: &str = "#8a90dd";
    pub(crate) const C30: &str = "#ffffff";
    pub(crate) const C31: &str = "#FFFFDE";
    pub(crate) const C32: &str = "#000021";
    pub(crate) const C33: &str = "#131300";
    pub(crate) const C34: &str = "#4e79a7";
    pub(crate) const C35: &str = "#f28e2c";
    pub(crate) const C36: &str = "#e15759";
    pub(crate) const C37: &str = "#76b7b2";
    pub(crate) const C38: &str = "#59a14f";
    pub(crate) const C39: &str = "#edc949";
    pub(crate) const C40: &str = "#af7aa1";
    pub(crate) const C41: &str = "#ff9da7";
    pub(crate) const C42: &str = "#9c755f";
    pub(crate) const C43: &str = "#bab0ab";
    pub(crate) const C44: &str = "#9370DB";
    pub(crate) const C45: &str = "#444444";
    pub(crate) const C46: &str = "#08427B";
    pub(crate) const C47: &str = "#073B6F";
    pub(crate) const C48: &str = "#686868";
    pub(crate) const C49: &str = "#8A8A8A";
    pub(crate) const C50: &str = "#1168BD";
    pub(crate) const C51: &str = "#3C7FC0";
    pub(crate) const C52: &str = "#438DD5";
    pub(crate) const C53: &str = "#B3B3B3";
    pub(crate) const C54: &str = "#85BBF0";
    pub(crate) const C55: &str = "#78A8D8";
    pub(crate) const C56: &str = "#CCCCCC";
    pub(crate) const C57: &str = "#BFBFBF";
    pub(crate) const C58: &str = "#efefef";
    pub(crate) const C59: &str = "#f1f1ff";
    pub(crate) const C60: &str = "#0e0e00";
    pub(crate) const C61: &str = "#f6f6ff";
    pub(crate) const C62: &str = "#090900";
    pub(crate) const C63: &str = "#fbfbff";
    pub(crate) const C64: &str = "#040400";
    pub(crate) const C65: &str = "#c7c7f1";
    pub(crate) const C66: &str = "#8493A6";
    pub(crate) const C67: &str = "#FFC3A0";
    pub(crate) const C68: &str = "#DCDDE1";
    pub(crate) const C69: &str = "#B8E994";
    pub(crate) const C70: &str = "#D1A36F";
    pub(crate) const C71: &str = "#C3CDE6";
    pub(crate) const C72: &str = "#FFB6C1";
    pub(crate) const C73: &str = "#496078";
    pub(crate) const C74: &str = "#F8F3E3";
    pub(crate) const C75: &str = "hsl(80, 100%, 56.2745098039%)";
    pub(crate) const C76: &str = "hsl(240, 100%, 86.2745098039%)";
    pub(crate) const C77: &str = "hsl(60, 100%, 63.5294117647%)";
    pub(crate) const C78: &str = "hsl(80, 100%, 76.2745098039%)";
    pub(crate) const C79: &str = "hsl(300, 100%, 76.2745098039%)";
    pub(crate) const C80: &str = "hsl(180, 100%, 56.2745098039%)";
    pub(crate) const C81: &str = "hsl(0, 100%, 56.2745098039%)";
    pub(crate) const C82: &str = "hsl(300, 100%, 56.2745098039%)";
    pub(crate) const C83: &str = "hsl(150, 100%, 56.2745098039%)";
    pub(crate) const C84: &str = "hsl(180, 100%, 66.2745098039%)";
}

/// D2 geometry/theme palette tokens consumed by `dialect/d2/render.rs`.
pub(crate) mod d2_geometry_colors {
    pub(crate) const C0: &str = "#FFFFFF";
    pub(crate) const C1: &str = "#000410";
    pub(crate) const C2: &str = "#0000B8";
    pub(crate) const C3: &str = "#9499AB";
    pub(crate) const C4: &str = "#CFD2DD";
    pub(crate) const C5: &str = "#C3DEF3";
    pub(crate) const C6: &str = "#EEF1F8";
    pub(crate) const C7: &str = "#0000E4";
    pub(crate) const C8: &str = "#5AA4DC";
    pub(crate) const C9: &str = "#E7E9EE";
    pub(crate) const C10: &str = "#F5F6F9";
    pub(crate) const C11: &str = "#008566";
    pub(crate) const C12: &str = "#45BBA5";
    pub(crate) const C13: &str = "#7ACCBD";
    pub(crate) const C14: &str = "#F1C759";
    pub(crate) const C15: &str = "#F9E088";
    pub(crate) const C16: &str = "#6D7284";
    pub(crate) const C17: &str = "#170206";
    pub(crate) const C18: &str = "#6F0019";
    pub(crate) const C19: &str = "#E07088";
    pub(crate) const C20: &str = "#D2B098";
    pub(crate) const C21: &str = "#A62543";
    pub(crate) const C22: &str = "#F3E0D2";
    pub(crate) const C23: &str = "#FAF1E6";
    pub(crate) const C24: &str = "#FFFBF8";
    pub(crate) const C25: &str = "#0A4EA6";
    pub(crate) const C26: &str = "#3182CD";
    pub(crate) const C27: &str = "#68A8E4";
    pub(crate) const C28: &str = "#F19CAE";
    pub(crate) const C29: &str = "#F4F6FA";
    pub(crate) const C30: &str = "#BBBEC9";
    pub(crate) const C31: &str = "#868A96";
    pub(crate) const C32: &str = "#676D7D";
    pub(crate) const C33: &str = "#3A3D49";
    pub(crate) const C34: &str = "#191C28";
    pub(crate) const C35: &str = "#6B8AFB";
    pub(crate) const C36: &str = "#3733E9";
    pub(crate) const C37: &str = "#070B67";
    pub(crate) const C38: &str = "#0B1197";
    pub(crate) const C39: &str = "#8B5DEE";
    pub(crate) const C40: &str = "#4918B1";
    pub(crate) const C41: &str = "#7240DD";
    pub(crate) const C42: &str = "#00607C";
    pub(crate) const C43: &str = "#01799D";
    pub(crate) const C44: &str = "#0A0F25";
    pub(crate) const C45: &str = "#676C7E";
    pub(crate) const C46: &str = "#DEE1EB";
    pub(crate) const C47: &str = "#0D32B2";
    pub(crate) const C48: &str = "#E3E9FD";
    pub(crate) const C49: &str = "#EDF0FD";
    pub(crate) const C50: &str = "#F7F8FE";
    pub(crate) const C51: &str = "#4A6FF3";
}

/// Shared DrawIR materializer table fills (T-155 emitter extraction).
pub(crate) const SHARED_EMITTER_HEADER_FILL: &str = "#eef2f7";
pub(crate) const SHARED_EMITTER_BODY_FILL: &str = "#ffffff";

/// Shared color tokens for PlantUML profile primitives (wire/flow/regex/files/
/// HCL/WBS/BPM and state/component/activity/sequence fallbacks).  The profile
/// module consumes these constants instead of embedding literals.
pub(crate) const PLANTUML_PROFILE_INK: &str = "#181818";
pub(crate) const PLANTUML_PROFILE_BLACK: &str = "#000000";
pub(crate) const PLANTUML_PROFILE_PANEL: &str = "#F1F1F1";
pub(crate) const PLANTUML_PROFILE_MAROON: &str = "#A80036";
pub(crate) const PLANTUML_PROFILE_DARK: &str = "#222222";
pub(crate) const PLANTUML_PROFILE_GRAY: &str = "#555555";
pub(crate) const PLANTUML_PROFILE_BACKGROUND: &str = "#FEFECE";
pub(crate) const PLANTUML_PROFILE_NOTE: &str = "#FEFFDD";
pub(crate) const PLANTUML_PROFILE_FILE_FOLD: &str = "#E1E8ED";
pub(crate) const PLANTUML_PROFILE_FILE_BODY: &str = "#CCD6DD";
pub(crate) const PLANTUML_PROFILE_FILE_DETAIL: &str = "#99AAB5";
pub(crate) const PLANTUML_PROFILE_FOLDER_BACK: &str = "#226699";
pub(crate) const PLANTUML_PROFILE_FOLDER_FRONT: &str = "#55ACEE";
pub(crate) const PLANTUML_PROFILE_RED: &str = "#FF0000";
pub(crate) const PLANTUML_PROFILE_BLUE: &str = "#0000FF";
pub(crate) const PLANTUML_PROFILE_LIFELINE: &str = "#E2E2F0";
pub(crate) const PLANTUML_PROFILE_GROUP: &str = "#EEEEEE";
pub(crate) const PLANTUML_PROFILE_ACTIVATION: &str = "#FFFFFF";
pub(crate) const PLANTUML_PROFILE_HIGHLIGHT: &str = "#FFFF00";
pub(crate) const PLANTUML_PROFILE_DIVIDER: &str = "#888888";
pub(crate) const PLANTUML_PROFILE_LEGEND_BG: &str = "#DDDDDD";
pub(crate) const PLANTUML_PROFILE_HANDWRITTEN_BG: &str = "#FFFFCC";
pub(crate) const PLANTUML_PROFILE_HANDWRITTEN_BORDER: &str = "#FFDD88";
pub(crate) const PLANTUML_PROFILE_CLASS_CIRCLE: &str = "#ADD1B2";
pub(crate) const PLANTUML_PROFILE_INTERFACE_CIRCLE: &str = "#B4A7E5";
pub(crate) const PLANTUML_PROFILE_ENUM_CIRCLE: &str = "#EB937F";
pub(crate) const PLANTUML_PROFILE_ABSTRACT_CIRCLE: &str = "#A9DCDF";
pub(crate) const PLANTUML_PROFILE_VIS_PUBLIC_FILL: &str = "#84BE84";
pub(crate) const PLANTUML_PROFILE_VIS_PUBLIC_STROKE: &str = "#038048";
pub(crate) const PLANTUML_PROFILE_VIS_PRIVATE_FILL: &str = "#F24D5C";
pub(crate) const PLANTUML_PROFILE_VIS_PRIVATE_STROKE: &str = "#C82930";
pub(crate) const PLANTUML_PROFILE_VIS_PROTECTED: &str = "#B38D22";
pub(crate) const PLANTUML_PROFILE_VIS_PACKAGE_FILL: &str = "#4177AF";
pub(crate) const PLANTUML_PROFILE_VIS_PACKAGE_STROKE: &str = "#1963A0";

pub(crate) fn plantuml_sprite_default_fill() -> &'static str {
    PLANTUML_PROFILE_BLACK
}

pub(crate) fn plantuml_sprite_url_fallback() -> &'static str {
    PLANTUML_PROFILE_ACTIVATION
}

pub(crate) fn plantuml_sprite_named_color(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some("#000000"),
        "white" => Some("#FFFFFF"),
        "red" => Some("#FF0000"),
        "green" => Some("#008000"),
        "blue" => Some("#0000FF"),
        "yellow" => Some("#FFFF00"),
        "cyan" | "aqua" => Some("#00FFFF"),
        "magenta" | "fuchsia" => Some("#FF00FF"),
        "orange" => Some("#FFA500"),
        "purple" => Some("#800080"),
        "lime" => Some("#00FF00"),
        "maroon" => Some("#800000"),
        "navy" => Some("#000080"),
        "olive" => Some("#808000"),
        "teal" => Some("#008080"),
        "silver" => Some("#C0C0C0"),
        "gray" | "grey" => Some("#808080"),
        "darkgray" | "darkgrey" => Some("#A9A9A9"),
        "lightgray" | "lightgrey" => Some("#D3D3D3"),
        "brown" => Some("#A52A2A"),
        "pink" => Some("#FFC0CB"),
        "coral" => Some("#FF7F50"),
        "crimson" => Some("#DC143C"),
        "gold" => Some("#FFD700"),
        "indigo" => Some("#4B0082"),
        "violet" => Some("#EE82EE"),
        "tan" => Some("#D2B48C"),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneStyle {
    pub font_family: String,
    pub font_size: f64,
    pub font_bold: bool,
    pub font_italic: bool,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: f64,
    pub text_color: Option<String>,
    pub opacity: Option<f64>,
    pub dash: Option<String>,
    pub linecap: Option<String>,
    pub linejoin: Option<String>,
    pub raw_style: Option<String>,
}

/// Resolved colors for Mermaid sequence primitives.  Layout/materializer code
/// consumes these tokens instead of spelling color literals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MermaidSequenceStyle {
    pub actor_fill: &'static str,
    pub actor_border: &'static str,
    pub actor_text: &'static str,
    pub signal: &'static str,
    pub note_fill: &'static str,
    pub note_stroke: &'static str,
    pub note_text: &'static str,
    pub number: &'static str,
    pub activation_fill: &'static str,
    pub activation_border: &'static str,
}

/// Resolved PlantUML sequence style tokens from profile defaults + skinparams.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantUmlSequenceStyle {
    pub font_family: String,
    pub font_size: f64,
    pub participant_font_size: f64,
    pub participant_font_family: String,
    pub participant_font_color: String,
    pub participant_font_italic: bool,
    pub participant_line_color: String,
    pub participant_line_thickness: f64,
    pub participant_rounded: bool,
    pub note_background: String,
    pub note_line_color: String,
    pub note_line_thickness: f64,
    pub activation_background: String,
    pub activation_line_color: String,
    pub shadow_delta: f64,
    pub arrow_color: String,
    pub arrow_thickness: f64,
    pub line_thickness: f64,
    pub stroke_color: String,
    pub participant_background: String,
    pub participant_padding: f64,
    pub root_margin: f64,
    pub max_message_size: Option<f64>,
    pub lifeline_color: String,
    pub handwritten: bool,
}

pub(crate) fn plantuml_skin_param_f64(
    map: &BTreeMap<String, String>,
    key: &str,
    default: f64,
) -> f64 {
    map.get(key)
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(default)
}

pub(crate) fn plantuml_skin_param_f64_opt(
    map: &BTreeMap<String, String>,
    key: &str,
) -> Option<f64> {
    map.get(key)
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
}

pub(crate) fn plantuml_skin_param_color(
    map: &BTreeMap<String, String>,
    key: &str,
    default: &str,
) -> String {
    let Some(value) = map.get(key) else {
        return default.to_string();
    };
    resolve_plantuml_color_token(value, default)
}

pub(crate) fn resolve_plantuml_color_token(token: &str, fallback: &str) -> String {
    let trimmed = token.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return trimmed.to_string();
        }
        plantuml_skin_color(hex).unwrap_or(fallback).to_string()
    } else {
        plantuml_skin_color(trimmed).unwrap_or(fallback).to_string()
    }
}

pub(crate) fn plantuml_style_lookup<'a>(
    skinparams: &'a BTreeMap<String, String>,
    path: &str,
    prop: &str,
) -> Option<&'a str> {
    skinparams
        .get(&format!("__style:{path}:{prop}"))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

pub(crate) fn plantuml_meta_style_lookup<'a>(
    skinparams: &'a BTreeMap<String, String>,
    section: &str,
    prop: &str,
) -> Option<&'a str> {
    let nested = format!("document/{section}");
    plantuml_style_lookup(skinparams, &nested, prop)
        .or_else(|| plantuml_style_lookup(skinparams, section, prop))
}

#[derive(Clone, Copy, Debug)]
pub struct DialectStyleResolver {
    profile: DialectProfile,
}

impl DialectStyleResolver {
    pub fn new(profile: DialectProfile) -> Self {
        Self { profile }
    }

    pub fn profile(&self) -> DialectProfile {
        self.profile
    }

    pub fn theme(&self) -> DialectTheme {
        self.profile.theme()
    }

    pub fn plantuml_sequence_style(
        &self,
        skinparams: &BTreeMap<String, String>,
    ) -> PlantUmlSequenceStyle {
        let mid = |key: &str| skinparams.get(key).map(|value| value.trim());
        let font_family = mid("defaultfontname")
            .filter(|value| !value.is_empty())
            .unwrap_or("SansSerif")
            .to_string();
        let default_font_size = plantuml_skin_param_f64(skinparams, "defaultfontsize", 13.0);
        let style_participant_font_size = plantuml_style_lookup(
            skinparams,
            "sequencediagram/participant",
            "fontsize",
        )
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0);
        let participant_font_size = style_participant_font_size.unwrap_or_else(|| {
            plantuml_skin_param_f64(
                skinparams,
                "participantfontsize",
                default_font_size.max(14.0),
            )
        });
        let participant_font_family = plantuml_style_lookup(
            skinparams,
            "sequencediagram/participant",
            "fontname",
        )
        .or_else(|| plantuml_style_lookup(skinparams, "sequencediagram", "fontname"))
        .unwrap_or(font_family.as_str())
        .to_string();
        let participant_font_color = plantuml_style_lookup(
            skinparams,
            "sequencediagram/participant",
            "fontcolor",
        )
        .map(|value| resolve_plantuml_color_token(value, PLANTUML_PROFILE_BLACK))
        .unwrap_or_else(|| PLANTUML_PROFILE_BLACK.to_string());
        let participant_font_italic = plantuml_style_lookup(
            skinparams,
            "sequencediagram/participant",
            "fontstyle",
        )
        .or_else(|| plantuml_style_lookup(skinparams, "sequencediagram", "fontstyle"))
        .is_some_and(|value| value.to_ascii_lowercase().contains("italic"));
        let stroke_color =
            plantuml_skin_param_color(skinparams, "linecolor", PLANTUML_PROFILE_INK);
        let participant_line_color = plantuml_style_lookup(
            skinparams,
            "sequencediagram/participant",
            "linecolor",
        )
        .map(|value| resolve_plantuml_color_token(value, stroke_color.as_str()))
        .or_else(|| {
            mid("participant.bordercolor")
                .or_else(|| mid("participantbordercolor"))
                .or_else(|| mid("sequence.bordercolor"))
                .map(|value| resolve_plantuml_color_token(value, stroke_color.as_str()))
        })
        .unwrap_or_else(|| stroke_color.clone());
        let participant_background = mid("participantbackgroundcolor")
            .or_else(|| mid("participant.backgroundcolor"))
            .or_else(|| mid("backgroundcolor"))
            .map(|value| resolve_plantuml_color_token(value, PLANTUML_PROFILE_LIFELINE))
            .unwrap_or_else(|| PLANTUML_PROFILE_LIFELINE.to_string());
        let participant_line_thickness = plantuml_style_lookup(
            skinparams,
            "sequencediagram/participant",
            "linethickness",
        )
        .and_then(|value| value.parse::<f64>().ok())
        .or_else(|| plantuml_skin_param_f64_opt(skinparams, "participant.linethickness"))
        .or_else(|| plantuml_skin_param_f64_opt(skinparams, "root.linethickness"))
        .or_else(|| plantuml_skin_param_f64_opt(skinparams, "linethickness"))
        .unwrap_or(0.5);
        let line_thickness = plantuml_skin_param_f64(skinparams, "linethickness", 0.5)
            .max(0.0)
            .max(
                mid("root.linethickness")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .unwrap_or(0.5),
            );
        let note_background = mid("notebackgroundcolor")
            .or_else(|| mid("note.backgroundcolor"))
            .map(|value| resolve_plantuml_color_token(value, PLANTUML_PROFILE_NOTE))
            .unwrap_or_else(|| PLANTUML_PROFILE_NOTE.to_string());
        let note_line_color = mid("notebordercolor")
            .or_else(|| mid("note.bordercolor"))
            .map(|value| resolve_plantuml_color_token(value, stroke_color.as_str()))
            .unwrap_or_else(|| stroke_color.clone());
        let note_line_thickness = plantuml_skin_param_f64_opt(skinparams, "note.linethickness")
            .or_else(|| plantuml_skin_param_f64_opt(skinparams, "root.linethickness"))
            .unwrap_or(0.5);
        let lifeline_color = plantuml_skin_param_color(
            skinparams,
            "sequencelifelinebordercolor",
            PLANTUML_PROFILE_INK,
        );
        let activation_background = mid("activationbackgroundcolor")
            .map(|value| resolve_plantuml_color_token(value, PLANTUML_PROFILE_ACTIVATION))
            .unwrap_or_else(|| PLANTUML_PROFILE_ACTIVATION.to_string());
        let activation_line_color = mid("activationbordercolor")
            .map(|value| resolve_plantuml_color_token(value, lifeline_color.as_str()))
            .unwrap_or_else(|| lifeline_color.clone());
        let shadow_delta = plantuml_skin_param_f64_opt(skinparams, "__delta_shadow")
            .filter(|value| *value > 0.0)
            .unwrap_or(0.0);
        let participant_rounded = !mid("_skin_rose").is_some_and(|value| value.eq_ignore_ascii_case("true"));
        PlantUmlSequenceStyle {
            font_family,
            font_size: default_font_size,
            participant_font_size,
            participant_font_family,
            participant_font_color,
            participant_font_italic,
            participant_line_color,
            participant_line_thickness,
            participant_rounded,
            note_background,
            note_line_color,
            note_line_thickness,
            activation_background,
            activation_line_color,
            shadow_delta,
            arrow_color: plantuml_skin_param_color(
                skinparams,
                "sequencearrowcolor",
                PLANTUML_PROFILE_INK,
            ),
            arrow_thickness: plantuml_skin_param_f64(skinparams, "sequencearrowthickness", 1.0),
            line_thickness,
            stroke_color,
            participant_background,
            participant_padding: plantuml_skin_param_f64(skinparams, "participantpadding", 0.0)
                .max(0.0),
            root_margin: plantuml_skin_param_f64(skinparams, "root.margin", 0.0).max(0.0),
            max_message_size: mid("maxmessagesize")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0),
            lifeline_color,
            handwritten: mid("handwritten")
                .is_some_and(|value| value.eq_ignore_ascii_case("true")),
        }
    }

    pub fn mermaid_sequence_style(&self) -> MermaidSequenceStyle {
        MermaidSequenceStyle {
            actor_fill: "#ECECFF",
            actor_border: "hsl(259.6261682243, 59.7765363128%, 87.9019607843%)",
            actor_text: "#333333",
            signal: "#333",
            note_fill: "#fff5ad",
            note_stroke: "#aaaa33",
            note_text: "#000000",
            number: "#ffffff",
            activation_fill: "#f4f4f4",
            activation_border: "#666",
        }
    }

    pub fn node_style(&self, op: &Operation) -> SceneStyle {
        let theme = self.theme();
        let mut style = SceneStyle {
            font_family: theme.font_family.to_string(),
            font_size: theme.font_size,
            font_bold: theme.text_bold,
            font_italic: false,
            fill: Some(theme.fill.to_string()),
            stroke: Some(theme.stroke.to_string()),
            stroke_width: theme.stroke_width,
            text_color: Some(theme.text_color.to_string()),
            opacity: None,
            dash: None,
            linecap: theme.shape_linejoin.map(str::to_string),
            linejoin: theme.shape_linejoin.map(str::to_string),
            raw_style: raw_style(op),
        };
        apply_op_style(op, &mut style, true);
        apply_d2_props(op, "d2_node", &mut style);
        style
    }

    pub fn edge_style(&self, op: &Operation) -> SceneStyle {
        let theme = self.theme();
        let mut style = SceneStyle {
            font_family: theme.font_family.to_string(),
            font_size: theme.edge_label_size,
            font_bold: theme.edge_label_bold,
            font_italic: theme.edge_label_italic,
            fill: None,
            stroke: Some(theme.edge_color.to_string()),
            stroke_width: theme.edge_width,
            text_color: Some(theme.edge_label_color.to_string()),
            opacity: None,
            dash: None,
            linecap: theme.edge_linecap.map(str::to_string),
            linejoin: theme.edge_linejoin.map(str::to_string),
            raw_style: raw_style(op),
        };
        apply_op_style(op, &mut style, false);
        apply_d2_props(op, "d2_edge", &mut style);
        style
    }

    pub fn container_style(&self, op: &Operation) -> SceneStyle {
        let mut style = self.node_style(op);
        // Container fills are usually translucent; the concrete D2/Mermaid
        // container policy remains in the family scene builder.
        if style.fill.as_deref() == Some(self.theme().background) {
            style.fill = None;
        }
        apply_d2_props(op, "d2_cluster", &mut style);
        style
    }
}

impl SceneStyle {
    pub fn raw_style(&self) -> Option<&str> {
        self.raw_style.as_deref()
    }
}

fn apply_op_style(op: &Operation, style: &mut SceneStyle, node: bool) {
    let Some(Attr::Dict(attrs)) = op.attrs.get("style") else {
        return;
    };
    if let Some(value) = attr_text(attrs, "fill") {
        style.fill = Some(value);
    }
    if let Some(value) = attr_text(attrs, "stroke") {
        style.stroke = Some(value);
    }
    if let Some(value) = attr_number(attrs, "stroke-width") {
        style.stroke_width = value;
    }
    if let Some(value) = attr_number(attrs, "font-size") {
        style.font_size = value;
    }
    if let Some(value) = attr_text(attrs, "font-family") {
        style.font_family = value;
    }
    if let Some(value) = attr_text(attrs, "font-color").or_else(|| attr_text(attrs, "color")) {
        style.text_color = Some(value);
    }
    if let Some(value) = attr_number(attrs, "opacity") {
        style.opacity = Some(value.clamp(0.0, 1.0));
    }
    if let Some(value) = attr_text(attrs, "stroke-dasharray").or_else(|| attr_text(attrs, "dash")) {
        style.dash = Some(value);
    }
    if let Some(value) = attr_text(attrs, "linecap") {
        style.linecap = Some(value);
    }
    if let Some(value) = attr_text(attrs, "linejoin") {
        style.linejoin = Some(value);
    }
    if let Some(value) = attr_bool(attrs, "bold").or_else(|| attr_bool(attrs, "font-weight")) {
        style.font_bold = value;
    }
    if let Some(value) = attr_bool(attrs, "italic").or_else(|| attr_bool(attrs, "font-style")) {
        style.font_italic = value;
    }
    if node && style.fill.as_deref() == Some("none") {
        style.fill = None;
    }
}

fn apply_d2_props(op: &Operation, attr: &str, style: &mut SceneStyle) {
    let Some(Attr::Dict(map)) = op.attrs.get(attr) else {
        return;
    };
    let Some(Attr::Dict(props)) = map.get("props") else {
        return;
    };
    let get = |key: &str| {
        props
            .get(&format!("style.{key}"))
            .and_then(|value| attr_text_value(value))
    };
    if let Some(value) = get("fill") {
        style.fill = Some(value);
    }
    if let Some(value) = get("stroke") {
        style.stroke = Some(value);
    }
    if let Some(value) = get("stroke-width").and_then(|value| parse_number(&value)) {
        style.stroke_width = value;
    }
    if let Some(value) = get("font-size").and_then(|value| parse_number(&value)) {
        style.font_size = value;
    }
    if let Some(value) = get("font-family") {
        style.font_family = value;
    }
    if let Some(value) = get("font-color").or_else(|| get("color")) {
        style.text_color = Some(value);
    }
    if let Some(value) = get("opacity").and_then(|value| parse_number(&value)) {
        style.opacity = Some(value.clamp(0.0, 1.0));
    }
    if let Some(value) = get("stroke-dash").or_else(|| get("dash")) {
        style.dash = Some(value);
    }
    if let Some(value) = get("bold").and_then(|value| parse_bool(&value)) {
        style.font_bold = value;
    }
    if let Some(value) = get("italic").and_then(|value| parse_bool(&value)) {
        style.font_italic = value;
    }
}

fn attr_text_value(value: &Attr) -> Option<String> {
    match value {
        Attr::Str(value) if !value.trim().is_empty() => Some(value.trim().to_string()),
        Attr::Int(value) => Some(value.to_string()),
        Attr::Float(value) if value.is_finite() => Some(value.to_string()),
        Attr::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn parse_number(value: &str) -> Option<f64> {
    value
        .trim()
        .trim_end_matches("px")
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn raw_style(op: &Operation) -> Option<String> {
    match op.attrs.get("style") {
        Some(Attr::Str(value)) if !value.is_empty() => Some(value.clone()),
        Some(Attr::Dict(_)) => Some("dict".to_string()),
        _ => None,
    }
}

fn attr_text(attrs: &std::collections::BTreeMap<String, Attr>, key: &str) -> Option<String> {
    match attrs.get(key) {
        Some(Attr::Str(value)) if !value.is_empty() => Some(value.clone()),
        Some(Attr::Float(value)) if value.is_finite() => Some(format!("{value}")),
        Some(Attr::Int(value)) => Some(value.to_string()),
        _ => None,
    }
}

fn attr_number(attrs: &std::collections::BTreeMap<String, Attr>, key: &str) -> Option<f64> {
    match attrs.get(key) {
        Some(Attr::Float(value)) if value.is_finite() => Some(*value),
        Some(Attr::Int(value)) => Some(*value as f64),
        Some(Attr::Str(value)) => value
            .trim()
            .trim_end_matches("px")
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite()),
        _ => None,
    }
}

fn attr_bool(attrs: &std::collections::BTreeMap<String, Attr>, key: &str) -> Option<bool> {
    match attrs.get(key) {
        Some(Attr::Bool(value)) => Some(*value),
        Some(Attr::Str(value)) => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        Some(Attr::Int(value)) => Some(*value != 0),
        _ => None,
    }
}

pub(crate) fn plantuml_skin_color(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some("#000000"),
        "white" => Some("#FFFFFF"),
        "red" => Some("#FF0000"),
        "green" => Some("#008000"),
        "blue" => Some("#0000FF"),
        "darkblue" => Some("#00008B"),
        "navy" => Some("#000080"),
        "gray" | "grey" => Some("#808080"),
        "silver" => Some("#C0C0C0"),
        "maroon" => Some("#800000"),
        "purple" => Some("#800080"),
        "orange" => Some("#FFA500"),
        "yellow" => Some("#FFFF00"),
        "cyan" => Some("#00FFFF"),
        "magenta" => Some("#FF00FF"),
        _ => None,
    }
}

pub(crate) const PLANTUML_PROFILE_MINDMAP_ROOT: &str = "#FFD700";
pub(crate) const PLANTUML_PROFILE_NAMED_BLUE: &str = "#0000FF";
pub(crate) const PLANTUML_PROFILE_NAMED_GREEN: &str = "#008000";
pub(crate) const PLANTUML_PROFILE_NAMED_WHITE: &str = "#FFFFFF";
pub(crate) const PLANTUML_PROFILE_NAMED_GRAY: &str = "#808080";

pub(crate) fn plantuml_named_color(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_lowercase().as_str() {
        "blue" => Some(PLANTUML_PROFILE_NAMED_BLUE),
        "gold" => Some(PLANTUML_PROFILE_MINDMAP_ROOT),
        "green" => Some(PLANTUML_PROFILE_NAMED_GREEN),
        "red" => Some(PLANTUML_PROFILE_RED),
        "black" => Some(PLANTUML_PROFILE_BLACK),
        "white" => Some(PLANTUML_PROFILE_NAMED_WHITE),
        "gray" | "grey" => Some(PLANTUML_PROFILE_NAMED_GRAY),
        _ => None,
    }
}


pub(crate) const PLANTUML_TIMING_LINE: &str = "#006400";
pub(crate) const PLANTUML_TIMING_ARROW: &str = "#00008B";
pub(crate) const PLANTUML_TIMING_CONSTRAINT: &str = "#8B0000";
pub(crate) const PLANTUML_TIMING_AXIS: &str = "#333333";
pub(crate) const PLANTUML_TIMING_FONT: &str = "#333333";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_theme_is_the_single_default_source() {
        let resolver = DialectStyleResolver::new(DialectProfile::D2);
        let style = resolver.node_style(&Operation::new("diagram.node"));
        let theme = DialectProfile::D2.theme();
        assert_eq!(style.font_family, theme.font_family);
        assert_eq!(style.fill.as_deref(), Some(theme.fill));
        assert_eq!(style.stroke.as_deref(), Some(theme.stroke));
        assert_eq!(style.stroke_width, theme.stroke_width);
    }

    #[test]
    fn op_style_overrides_resolve_into_tokens() {
        let op = Operation::new("diagram.node").with_attr(
            "style",
            Attr::dict([
                ("fill", Attr::str("#112233")),
                ("stroke", Attr::str("#445566")),
                ("stroke-width", Attr::float(3.0)),
                ("font-size", Attr::float(20.0)),
                ("font-family", Attr::str("Test Sans")),
                ("font-color", Attr::str("#778899")),
                ("opacity", Attr::float(1.4)),
                ("stroke-dasharray", Attr::str("4,2")),
                ("bold", Attr::Bool(true)),
                ("italic", Attr::Bool(true)),
            ]),
        );
        let style = DialectStyleResolver::new(DialectProfile::Mermaid).node_style(&op);
        assert_eq!(style.fill.as_deref(), Some("#112233"));
        assert_eq!(style.stroke.as_deref(), Some("#445566"));
        assert_eq!(style.stroke_width, 3.0);
        assert_eq!(style.font_size, 20.0);
        assert_eq!(style.font_family, "Test Sans");
        assert_eq!(style.text_color.as_deref(), Some("#778899"));
        assert_eq!(style.opacity, Some(1.0));
        assert_eq!(style.dash.as_deref(), Some("4,2"));
        assert!(style.font_bold && style.font_italic);
        assert_eq!(style.raw_style.as_deref(), Some("dict"));
    }

    #[test]
    fn edge_defaults_use_edge_theme_tokens() {
        let resolver = DialectStyleResolver::new(DialectProfile::PlantUml);
        let style = resolver.edge_style(&Operation::new("diagram.edge"));
        let theme = DialectProfile::PlantUml.theme();
        assert_eq!(style.font_size, theme.edge_label_size);
        assert_eq!(style.stroke.as_deref(), Some(theme.edge_color));
        assert_eq!(style.stroke_width, theme.edge_width);
        assert_eq!(style.text_color.as_deref(), Some(theme.edge_label_color));
    }

    #[test]
    fn d2_nested_style_props_resolve_into_same_tokens() {
        let op = Operation::new("diagram.node").with_attr(
            "d2_node",
            Attr::dict([(
                "props",
                Attr::dict([
                    ("style.fill", Attr::str("#abcdef")),
                    ("style.stroke", Attr::str("#123456")),
                    ("style.font-size", Attr::str("22")),
                    ("style.bold", Attr::str("true")),
                ]),
            )]),
        );
        let style = DialectStyleResolver::new(DialectProfile::D2).node_style(&op);
        assert_eq!(style.fill.as_deref(), Some("#abcdef"));
        assert_eq!(style.stroke.as_deref(), Some("#123456"));
        assert_eq!(style.font_size, 22.0);
        assert!(style.font_bold);
    }

    #[test]
    fn plantuml_sequence_skinparams_resolve_into_tokens() {
        let mut skinparams = BTreeMap::new();
        skinparams.insert("defaultfontname".to_string(), "Verdana".to_string());
        skinparams.insert("defaultfontsize".to_string(), "15".to_string());
        skinparams.insert("participantpadding".to_string(), "10".to_string());
        skinparams.insert("root.margin".to_string(), "5".to_string());
        skinparams.insert("backgroundcolor".to_string(), "white".to_string());
        skinparams.insert("linecolor".to_string(), "black".to_string());
        skinparams.insert("linethickness".to_string(), "1".to_string());
        skinparams.insert("sequencearrowcolor".to_string(), "green".to_string());
        let style = DialectStyleResolver::new(DialectProfile::PlantUml)
            .plantuml_sequence_style(&skinparams);
        assert_eq!(style.font_family, "Verdana");
        assert_eq!(style.font_size, 15.0);
        assert_eq!(style.participant_font_size, 15.0);
        assert_eq!(style.participant_padding, 10.0);
        assert_eq!(style.root_margin, 5.0);
        assert_eq!(style.participant_background, "#FFFFFF");
        assert_eq!(style.stroke_color, "#000000");
        assert_eq!(style.line_thickness, 1.0);
        assert_eq!(style.arrow_color, "#008000");
    }
}
