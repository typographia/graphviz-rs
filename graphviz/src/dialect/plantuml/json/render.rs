use super::layout::{JsonArrow, JsonBox, JsonLayout};
use crate::frontends::common::DrawBuilder;
use drawing_ir::Attr;
use std::collections::BTreeMap;

const FONT_SIZE: f64 = 14.0;
const PADDING: f64 = 5.0;
const ENTITY_BG: &str = crate::dialect::style::PLANTUML_PROFILE_PANEL;
const TEXT_COLOR: &str = crate::dialect::style::PLANTUML_PROFILE_BLACK;
const BORDER_COLOR: &str = crate::dialect::style::PLANTUML_PROFILE_BLACK;

fn baseline_offset() -> f64 {
    super::font_metrics::ascent("SansSerif", FONT_SIZE, false, false) + 2.0
}

fn line_height() -> f64 {
    super::font_metrics::line_height("SansSerif", FONT_SIZE, false, false)
}

fn fc(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else {
        let s = format!("{v:.4}");
        let bytes = s.as_bytes();
        let dot = s.find('.').unwrap();
        let mut end = s.len();
        while end > dot + 1 && bytes[end - 1] == b'0' {
            end -= 1;
        }
        if end == dot + 1 {
            end = dot;
        }
        s[..end].to_string()
    }
}

fn rect_geom(x: f64, y: f64, w: f64, h: f64) -> BTreeMap<String, Attr> {
    let mut g = BTreeMap::new();
    g.insert("shape".to_string(), Attr::str("rect"));
    g.insert("x".to_string(), Attr::float(x));
    g.insert("y".to_string(), Attr::float(y));
    g.insert("width".to_string(), Attr::float(w));
    g.insert("height".to_string(), Attr::float(h));
    g.insert("rx".to_string(), Attr::float(5.0));
    g.insert("ry".to_string(), Attr::float(5.0));
    g
}

fn path_geom(d: String) -> BTreeMap<String, Attr> {
    let mut g = BTreeMap::new();
    g.insert("shape".to_string(), Attr::str("path"));
    g.insert("d".to_string(), Attr::str(d));
    g
}

pub(super) fn render_layout(layout: &JsonLayout, builder: &mut DrawBuilder) {
    for (idx, jbox) in layout.boxes.iter().enumerate() {
        render_box(builder, idx, jbox);
    }
    for (idx, arrow) in layout.arrows.iter().enumerate() {
        render_arrow(builder, idx, arrow);
    }
}

fn render_box(builder: &mut DrawBuilder, idx: usize, jbox: &JsonBox) {
    let (x, y, w, h) = (jbox.x, jbox.y, jbox.width, jbox.height);
    builder.shape_geometry_styled(
        format!("json-box-bg-{idx}"),
        rect_geom(x, y, w, h),
        ENTITY_BG,
        ENTITY_BG,
        1.5,
        &[],
    );
    let has_keys = jbox.rows.iter().any(|r| r.key.is_some());
    let bl = baseline_offset();
    let lh = line_height();
    for (i, row) in jbox.rows.iter().enumerate() {
        let text_y = row.y_top + bl;
        if let Some(key) = &row.key {
            let _ = builder.text_styled(
                format!("json-key-{idx}-{i}"),
                x + PADDING,
                text_y,
                std::slice::from_ref(key),
                "start",
                FONT_SIZE,
                TEXT_COLOR,
                Some("sans-serif"),
                true,
            );
        }
        let val_x = if has_keys {
            jbox.separator_x + PADDING
        } else {
            x + PADDING
        };
        for (li, line) in row.value_lines.iter().enumerate() {
            let line_y = text_y + li as f64 * lh;
            let _ = builder.text_styled(
                format!("json-val-{idx}-{i}-{li}"),
                val_x,
                line_y,
                std::slice::from_ref(line),
                "start",
                FONT_SIZE,
                TEXT_COLOR,
                Some("sans-serif"),
                false,
            );
        }
        if has_keys {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("line"));
            g.insert(
                "points".to_string(),
                Attr::Array(vec![
                    Attr::float(jbox.separator_x),
                    Attr::float(row.y_top),
                    Attr::float(jbox.separator_x),
                    Attr::float(row.y_top + row.height),
                ]),
            );
            builder.shape_geometry_styled(
                format!("json-sep-{idx}-{i}"),
                g,
                "none",
                BORDER_COLOR,
                1.0,
                &[],
            );
        }
        if i < jbox.rows.len() - 1 {
            let ly = row.y_top + row.height;
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("line"));
            g.insert(
                "points".to_string(),
                Attr::Array(vec![
                    Attr::float(x),
                    Attr::float(ly),
                    Attr::float(x + w),
                    Attr::float(ly),
                ]),
            );
            builder.shape_geometry_styled(
                format!("json-rowline-{idx}-{i}"),
                g,
                "none",
                BORDER_COLOR,
                1.0,
                &[],
            );
        }
    }
    builder.shape_geometry_styled(
        format!("json-box-border-{idx}"),
        rect_geom(x, y, w, h),
        "none",
        BORDER_COLOR,
        1.5,
        &[],
    );
}

fn render_arrow(builder: &mut DrawBuilder, idx: usize, arrow: &JsonArrow) {
    let (fx, fy, tx, ty) = (arrow.from_x, arrow.from_y, arrow.to_x, arrow.to_y);
    const POINTS0_OFFSET: f64 = 1.25;
    const VERY_FIRST_LEN: f64 = 13.0;
    let p0_x = fx + POINTS0_OFFSET;
    let p0_y = fy;
    let dy_full = ty - fy;
    let dx_gap = tx - fx;
    let very_first_x = p0_x - VERY_FIRST_LEN;
    let use_two_segments = dy_full.abs() > dx_gap;
    if use_two_segments {
        render_arrow_two_segments(builder, idx, p0_x, p0_y, fy, tx, dy_full, dx_gap, very_first_x);
    } else {
        render_arrow_one_segment(builder, idx, p0_x, p0_y, fy, tx, ty, dy_full, very_first_x);
    }
}

fn render_arrow_one_segment(
    builder: &mut DrawBuilder,
    idx: usize,
    p0_x: f64,
    p0_y: f64,
    fy: f64,
    tx: f64,
    _ty: f64,
    dy_full: f64,
    very_first_x: f64,
) {
    const CURVE_END_INSET: f64 = 7.6;
    const TIP_LEN: f64 = 7.77;
    const CP2_CAP: f64 = 15.0;
    let dx_chord = tx - p0_x;
    let chord_len = (dx_chord * dx_chord + dy_full * dy_full).sqrt();
    let chord_ux = if chord_len > 1e-9 {
        dx_chord / chord_len
    } else {
        1.0
    };
    let end_x = tx - CURVE_END_INSET * chord_ux;
    let dx = end_x - p0_x;
    let end_y = if dy_full.abs() < 1e-9 {
        fy
    } else {
        let base = 17.6 / (11.6 + dy_full.abs());
        let mult = 1.0 + (dx - 55.0).max(0.0) * 0.021;
        fy + dy_full * base * mult
    };
    let dy = end_y - p0_y;
    let abs_dy = dy.abs();
    let cp1_frac = 0.324 + 0.038 * (1.0 - (-abs_dy / 11.0).exp());
    let cp1_x = p0_x + dx * cp1_frac;
    let cp1_y = p0_y;
    let cp2_effect = if abs_dy <= CP2_CAP {
        1.0065 * abs_dy - 0.0658 * abs_dy * abs_dy
    } else {
        let cap_val = 1.0065 * CP2_CAP - 0.0658 * CP2_CAP * CP2_CAP;
        cap_val + 0.746 * (abs_dy - CP2_CAP)
    };
    let cp2_base = 0.126 + 0.002 * (dx - 35.0).max(0.0);
    let cp2_x = p0_x + 2.0 * dx / 3.0 + cp2_base + cp2_effect;
    let cp2_y_correction = (abs_dy - 14.0).max(0.0) * 0.0095;
    let dy_sign = if dy >= 0.0 { 1.0 } else { -1.0 };
    let cp2_y = p0_y + 0.4912 * dy - 0.0372 * abs_dy + cp2_y_correction * abs_dy * dy_sign;
    let d = format!(
        "M{} {} L{} {} C{} {} {} {} {} {}",
        fc(very_first_x),
        fc(fy),
        fc(p0_x),
        fc(p0_y),
        fc(cp1_x),
        fc(cp1_y),
        fc(cp2_x),
        fc(cp2_y),
        fc(end_x),
        fc(end_y)
    );
    builder.shape_geometry_styled(
        format!("json-arrow-{idx}"),
        path_geom(d),
        "none",
        BORDER_COLOR,
        1.0,
        &[("dash", "3,3")],
    );
    emit_arrowhead_and_spot(builder, idx, end_x, end_y, cp2_x, cp2_y, very_first_x, fy, TIP_LEN);
}

fn render_arrow_two_segments(
    builder: &mut DrawBuilder,
    idx: usize,
    p0_x: f64,
    p0_y: f64,
    fy: f64,
    to_x: f64,
    dy_full: f64,
    dx_gap: f64,
    very_first_x: f64,
) {
    const TIP_LEN: f64 = 7.77;
    let dx_s1 = to_x - p0_x;
    let frac = dy_full.abs().atan2(dx_s1) / std::f64::consts::PI * 0.985;
    let dy_s1 = dy_full * frac;
    let cp1_s1_x = p0_x + dx_s1 * 0.502;
    let cp1_s1_y = p0_y;
    let cp2_s1_x = p0_x + dx_s1 * 0.550;
    let cp2_s1_y = p0_y + dy_s1 * 0.575;
    let end1_x = to_x;
    let end1_y = p0_y + dy_s1;
    let tang_x = 3.0 * (end1_x - cp2_s1_x);
    let tang_y = 3.0 * (end1_y - cp2_s1_y);
    let slope = tang_y / tang_x;
    let dx_s2 = dx_gap * 0.323;
    let dy_s2 = dx_s2 * slope;
    let cp1_s2_x = end1_x + dx_s2 / 3.0;
    let cp1_s2_y = end1_y + dy_s2 / 3.0;
    let cp2_s2_x = end1_x + dx_s2 * 2.0 / 3.0;
    let cp2_s2_y = end1_y + dy_s2 * 2.0 / 3.0;
    let end2_x = end1_x + dx_s2;
    let end2_y = end1_y + dy_s2;
    let d = format!(
        "M{} {} L{} {} C{} {} {} {} {} {} C{} {} {} {} {} {}",
        fc(very_first_x),
        fc(fy),
        fc(p0_x),
        fc(p0_y),
        fc(cp1_s1_x),
        fc(cp1_s1_y),
        fc(cp2_s1_x),
        fc(cp2_s1_y),
        fc(end1_x),
        fc(end1_y),
        fc(cp1_s2_x),
        fc(cp1_s2_y),
        fc(cp2_s2_x),
        fc(cp2_s2_y),
        fc(end2_x),
        fc(end2_y)
    );
    builder.shape_geometry_styled(
        format!("json-arrow-{idx}"),
        path_geom(d),
        "none",
        BORDER_COLOR,
        1.0,
        &[("dash", "3,3")],
    );
    emit_arrowhead_and_spot(
        builder,
        idx,
        end2_x,
        end2_y,
        cp2_s2_x,
        cp2_s2_y,
        very_first_x,
        fy,
        TIP_LEN,
    );
}

fn emit_arrowhead_and_spot(
    builder: &mut DrawBuilder,
    idx: usize,
    end_x: f64,
    end_y: f64,
    cp2_x: f64,
    cp2_y: f64,
    very_first_x: f64,
    fy: f64,
    tip_len: f64,
) {
    let tan_dx = end_x - cp2_x;
    let tan_dy = end_y - cp2_y;
    let tan_len = (tan_dx * tan_dx + tan_dy * tan_dy).sqrt();
    let (ux, uy) = if tan_len > 1e-9 {
        (tan_dx / tan_len, tan_dy / tan_len)
    } else {
        (1.0, 0.0)
    };
    let tip_x = end_x + ux * tip_len;
    let tip_y = end_y + uy * tip_len;
    let factor = 0.4;
    let factor2 = 0.3;
    let dx_tip = ux * tip_len;
    let dy_tip = uy * tip_len;
    let p3 = (end_x + factor * dy_tip, end_y - factor * dx_tip);
    let p4 = (end_x - factor * dy_tip, end_y + factor * dx_tip);
    let p11 = (end_x + factor2 * dx_tip, end_y + factor2 * dy_tip);
    let d = format!(
        "M{} {} L{} {} L{} {} L{} {} L{} {}",
        fc(p4.0),
        fc(p4.1),
        fc(p11.0),
        fc(p11.1),
        fc(p3.0),
        fc(p3.1),
        fc(tip_x),
        fc(tip_y),
        fc(p4.0),
        fc(p4.1)
    );
    builder.shape_geometry_styled(
        format!("json-arrowhead-{idx}"),
        path_geom(d),
        BORDER_COLOR,
        "none",
        0.0,
        &[],
    );
    let mut g = BTreeMap::new();
    g.insert("shape".to_string(), Attr::str("ellipse"));
    g.insert("x".to_string(), Attr::float(very_first_x - 3.0));
    g.insert("y".to_string(), Attr::float(fy - 3.0));
    g.insert("width".to_string(), Attr::float(6.0));
    g.insert("height".to_string(), Attr::float(6.0));
    builder.shape_geometry_styled(
        format!("json-spot-{idx}"),
        g,
        BORDER_COLOR,
        BORDER_COLOR,
        1.0,
        &[],
    );
}
