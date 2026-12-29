//! Generic non-graph materialization fallback shared by text dialects.

use crate::common::text_metrics::measure_label_lines;
use crate::dialect::emit::{ContentLayout, attr_str_opt, content_frame, materialize_table};
use crate::dialect_profile::{DialectProfile, DialectTextMetrics};
use crate::frontends::common::DrawBuilder;
use drawing_ir::Operation;
use drawing_ir::semantics::chart_info;
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};

pub(crate) fn materialize(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    builder: &mut DrawBuilder,
    start_y: f64,
    profile: DialectProfile,
) -> Option<ContentLayout> {
    let theme = profile.theme();
    if let Some(layout) =
        super::dialect_non_graph_content(profile, ops, metrics, builder)
    {
        return Some(layout);
    }
    let mut cursor_y = start_y;
    let mut max_right = 1.0f64;
    let mut index = 0usize;
    let mut emitted = false;
    let mut exact_canvas: Option<(f64, f64)> = None;
    for op in ops {
        let mut lines: Vec<String> = Vec::new();
        let mut title: Option<String> = None;
        if super::dialect_skips_non_graph_text(profile, &op.name) {
            continue;
        }
        match op.name.as_str() {
            "diagram.table" => {
                let right = materialize_table(
                    op,
                    &mut index,
                    &mut cursor_y,
                    start_y,
                    metrics,
                    font,
                    builder,
                    &theme,
                );
                max_right = max_right.max(right);
                cursor_y += 8.0;
                emitted = true;
                continue;
            }
            "diagram.chart" => {
                if let Some(chart) = chart_info(op) {
                    title = Some(chart.title.unwrap_or_else(|| chart.kind.clone()));
                    if !chart.categories.is_empty() {
                        lines.push(chart.categories.join(", "));
                    }
                    for series in chart.series {
                        if let Some(name) = series.name {
                            lines.push(name);
                        }
                    }
                    for slice in chart.slices {
                        lines.push(slice.label);
                    }
                }
            }
            "diagram.text" => {
                if let Some((w, h)) =
                    super::dialect_text_profile_content(profile, op, builder)
                {
                    exact_canvas = Some(match exact_canvas {
                        Some((ew, eh)) => (ew.max(w), eh.max(h)),
                        None => (w, h),
                    });
                    max_right = max_right.max(w);
                    cursor_y = cursor_y.max(h);
                    emitted = true;
                    index += 1;
                    continue;
                }
                let content = attr_str_opt(op, "content").unwrap_or("");
                lines.extend(content.lines().take(16).map(str::to_string));
            }
            _ => continue,
        }
        if let Some(title) = title
            && !title.is_empty()
        {
            lines.insert(0, title);
        }
        if lines.is_empty() {
            continue;
        }
        let extent = measure_label_lines(metrics, font, &lines);
        let width = extent.width + 16.0;
        let height = extent.height + 8.0;
        let x = 8.0;
        let y = cursor_y;
        content_frame(
            builder, index, x, y, width, height, &lines, metrics, font, &theme,
        );
        max_right = max_right.max(x + width);
        cursor_y += height + 8.0;
        index += 1;
        emitted = true;
    }
    emitted.then_some(ContentLayout {
        width: if let Some((w, _)) = exact_canvas {
            w
        } else {
            max_right + 8.0
        },
        height: if let Some((_, h)) = exact_canvas {
            h
        } else {
            (cursor_y + 8.0).max(1.0)
        },
        exact_canvas,
        view_box: None,
        suppress_background: false,
    })
}

