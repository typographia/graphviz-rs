use std::collections::{BTreeSet, HashMap};

use super::font_metrics;
use super::model::{TimingDiagram, TimingParticipantKind};

type Result<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------------------
// Layout output types
// ---------------------------------------------------------------------------

/// Fully positioned timing diagram ready for rendering.
#[derive(Debug)]
pub struct TimingLayout {
    pub tracks: Vec<TimingTrackLayout>,
    pub messages: Vec<TimingMsgLayout>,
    pub constraints: Vec<TimingConstraintLayout>,
    pub notes: Vec<TimingNoteLayout>,
    pub time_axis: TimingTimeAxis,
    pub width: f64,
    pub height: f64,
    /// Left edge of the chart border (MARGIN after shift).
    pub chart_left: f64,
    /// Right edge of the chart border (chart_x + chart_width + 5 after shift).
    pub chart_right: f64,
    /// Top edge of the chart border (MARGIN after shift).
    pub chart_top: f64,
    pub name_font_size: f64,
    pub state_font_size: f64,
    pub arrow_font_size: f64,
    pub constraint_font_size: f64,
    pub axis_font_size: f64,
}

/// A single participant track (horizontal lane).
#[derive(Debug)]
pub struct TimingTrackLayout {
    pub name: String,
    pub y: f64,
    pub height: f64,
    pub is_robust: bool,
    pub segments: Vec<TimingSegmentLayout>,
    pub state_labels: Vec<String>,
    pub header_height: f64,
}

/// A horizontal segment in which a participant stays at a given state.
#[derive(Debug)]
pub struct TimingSegmentLayout {
    pub state: String,
    pub x_start: f64,
    pub x_end: f64,
    pub y: f64,
    pub is_robust: bool,
}

/// A message arrow between participants.
#[derive(Debug)]
pub struct TimingMsgLayout {
    pub from_x: f64,
    pub from_y: f64,
    pub to_x: f64,
    pub to_y: f64,
    pub label: String,
}

/// A constraint annotation (double-ended arrow).
#[derive(Debug)]
pub struct TimingConstraintLayout {
    pub x_start: f64,
    pub x_end: f64,
    pub y: f64,
    pub label: String,
}

/// A positioned note attached to a participant track.
#[derive(Debug, Clone)]
pub struct TimingNoteLayout {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub connector: Option<(f64, f64, f64, f64)>,
}

/// The time axis drawn below all tracks.
#[derive(Debug)]
pub struct TimingTimeAxis {
    pub y: f64,
    /// Regular-interval grid ticks (evenly spaced).
    pub grid_ticks: Vec<TimingTick>,
    /// Axis label ticks (only at state-change times).
    pub ticks: Vec<TimingTick>,
}

/// A single tick mark on the time axis.
#[derive(Debug)]
pub struct TimingTick {
    pub x: f64,
    pub label: String,
}

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const MARGIN: f64 = 10.0;
/// Java adds additional right/bottom padding beyond the chart border.
const MARGIN_RIGHT_BOTTOM: f64 = 16.0;
const FONT_SIZE: f64 = 12.0;
const NAME_FONT_SIZE: f64 = 14.0;
const STATE_LEVEL_SPACING: f64 = 20.0;
const STATE_AREA_PADDING: f64 = 28.0;
const CONCISE_BODY_EXTRA: f64 = 39.0;
const CONCISE_RIBBON_HEIGHT: f64 = 24.0;
const CONCISE_BOTTOM_MARGIN: f64 = 10.0;
const CONSTRAINT_TOP_MARGIN: f64 = 5.0;
const LABEL_PAD: f64 = 5.0;
const NOTE_GAP: f64 = 16.0;
const NOTE_PAD_H: f64 = 8.0;
const NOTE_PAD_V: f64 = 6.0;
const MIN_NOTE_WIDTH: f64 = 60.0;
const MIN_NOTE_HEIGHT: f64 = 28.0;

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Perform layout for a timing diagram.
pub fn layout_timing(td: &TimingDiagram, skin: &super::TimingStyle) -> Result<TimingLayout> {
    tm_debug!(
        "layout_timing: {} participants, {} state_changes, {} messages, {} constraints",
        td.participants.len(),
        td.state_changes.len(),
        td.messages.len(),
        td.constraints.len(),
    );

    let default_fs = skin.default_font_size;
    let name_font_size = default_fs.unwrap_or(NAME_FONT_SIZE);
    let state_font_size = default_fs.unwrap_or(FONT_SIZE);
    let arrow_font_size = skin.arrow_font_size.unwrap_or(default_fs.unwrap_or(FONT_SIZE));
    let constraint_font_size = default_fs.unwrap_or(FONT_SIZE);
    let axis_font_size = arrow_font_size;
    let name_lh = font_metrics::line_height("SansSerif", name_font_size, false, false);
    let header_h = name_lh + 1.0;
    let state_lh = font_metrics::line_height("SansSerif", state_font_size, false, false);
    let axis_lh = font_metrics::line_height("SansSerif", axis_font_size, false, false);

    // Collect all unique absolute times to build the time scale
    let all_times = collect_all_times(td);
    let (time_min, time_max) = time_range(&all_times);

    let states_per_participant = collect_states(td);
    let max_state_width = states_per_participant
        .values()
        .flat_map(|s| s.iter())
        .map(|s| font_metrics::text_width(s, "SansSerif", state_font_size, false, false))
        .fold(0.0_f64, f64::max);
    let chart_x = MARGIN + LABEL_PAD + max_state_width;

    // Scale: map [time_min .. time_max] to pixel range
    let time_span = (time_max - time_min).max(1) as f64;
    let tick_interval = compute_tick_interval(time_span);
    let chart_time_max =
        ((time_max as f64 / tick_interval).ceil() * tick_interval + tick_interval) as i64;
    let chart_time_span = (chart_time_max - time_min) as f64;
    let px_per_unit = 0.5_f64;
    let chart_width = (chart_time_span * px_per_unit).max(200.0);

    let time_to_x = |t: i64| -> f64 { chart_x + (t - time_min) as f64 * px_per_unit };

    // --- Tracks ---
    let mut tracks: Vec<TimingTrackLayout> = Vec::new();
    let mut participant_changes: HashMap<String, Vec<(i64, String)>> = HashMap::new();
    let mut track_idx_by_id: HashMap<String, usize> = HashMap::new();
    let mut track_rect_map: HashMap<String, (f64, f64, f64, f64)> = HashMap::new();
    let mut current_y = MARGIN;

    for participant in &td.participants {
        let pid = participant.id().to_string();
        let is_robust = participant.kind == TimingParticipantKind::Robust;
        let state_labels = states_per_participant
            .get(&pid)
            .cloned()
            .unwrap_or_default();
        let num_states = state_labels.len().max(1);
        let track_h = if is_robust {
            header_h + STATE_AREA_PADDING + (num_states as f64 - 1.0) * STATE_LEVEL_SPACING
        } else {
            header_h + state_lh + CONCISE_BODY_EXTRA
        };

        // Gather state changes for this participant, sorted by time
        let mut changes: Vec<(i64, String)> = td
            .state_changes
            .iter()
            .filter(|sc| sc.participant == pid)
            .map(|sc| (sc.time, sc.state.clone()))
            .collect();
        changes.sort_by_key(|(t, _)| *t);
        participant_changes.insert(pid.clone(), changes.clone());

        let state_area_top = current_y + header_h + 10.0;
        let concise_center_y = concise_ribbon_center(current_y, track_h);
        let mut segments: Vec<TimingSegmentLayout> = Vec::new();
        for i in 0..changes.len() {
            let (t_start, ref state) = changes[i];
            let t_end = if i + 1 < changes.len() {
                changes[i + 1].0
            } else {
                chart_time_max
            };

            let level = state_labels.iter().position(|s| s == state).unwrap_or(0);
            let level_y = if is_robust {
                state_area_top + (num_states as f64 - 1.0 - level as f64) * STATE_LEVEL_SPACING
            } else {
                concise_center_y
            };

            let x_start = time_to_x(t_start);
            let x_end = time_to_x(t_end);

            segments.push(TimingSegmentLayout {
                state: state.clone(),
                x_start,
                x_end,
                y: level_y,
                is_robust,
            });
        }

        let rect_x = segments.first().map_or(chart_x, |seg| seg.x_start);
        let rect_right = segments
            .last()
            .map_or(chart_x + chart_width, |seg| seg.x_end);
        track_rect_map.insert(
            pid.clone(),
            (rect_x, current_y, rect_right - rect_x, track_h),
        );

        let track_idx = tracks.len();
        tracks.push(TimingTrackLayout {
            name: participant.name.clone(),
            y: current_y,
            height: track_h,
            is_robust,
            segments,
            state_labels,
            header_height: header_h,
        });
        track_idx_by_id.insert(pid.clone(), track_idx);

        current_y += track_h;
    }

    // --- Messages ---
    let mut messages: Vec<TimingMsgLayout> = Vec::new();
    for msg in &td.messages {
        let from_idx = track_idx_by_id.get(&msg.from).copied();
        let to_idx = track_idx_by_id.get(&msg.to).copied();
        let from_changes = participant_changes.get(&msg.from);
        let to_changes = participant_changes.get(&msg.to);
        if let (Some(from_idx), Some(to_idx), Some(from_changes), Some(to_changes)) =
            (from_idx, to_idx, from_changes, to_changes)
        {
            let from_x = time_to_x(msg.from_time);
            let to_x = time_to_x(msg.to_time);
            let from_ys = projection_ys(&tracks[from_idx], from_changes, msg.from_time);
            let to_ys = projection_ys(&tracks[to_idx], to_changes, msg.to_time);
            let Some(((from_x, from_y), (to_x, to_y))) =
                shortest_projection_pair(from_x, &from_ys, to_x, &to_ys)
            else {
                continue;
            };
            messages.push(TimingMsgLayout {
                from_x,
                from_y,
                to_x,
                to_y,
                label: msg.label.clone(),
            });
        }
    }

    // --- Constraints ---
    let mut constraints: Vec<TimingConstraintLayout> = Vec::new();
    for c in &td.constraints {
        let (y, margin_x) = if let Some(track_idx) = track_idx_by_id.get(&c.participant).copied() {
            let track = &tracks[track_idx];
            let y = if track.is_robust {
                track
                    .segments
                    .iter()
                    .map(|segment| segment.y)
                    .fold(current_y, f64::min)
                    - (state_lh + CONSTRAINT_TOP_MARGIN) * 0.5
            } else {
                concise_ribbon_top(track.y, track.height) - (state_lh + CONSTRAINT_TOP_MARGIN) * 0.5
            };
            (y, if track.is_robust { 2.5 } else { 1.0 })
        } else {
            (current_y, 1.0)
        };
        constraints.push(TimingConstraintLayout {
            x_start: time_to_x(c.start_time) + margin_x,
            x_end: time_to_x(c.end_time) - margin_x,
            y,
            label: c.label.clone(),
        });
    }

    // --- Time axis ---
    let axis_y = current_y;

    // Grid ticks: evenly spaced at tick_interval from time_min to chart_time_max
    let grid_ticks = build_grid_ticks(time_min, chart_time_max, tick_interval, &time_to_x);

    // Label ticks: only at state-change times (the @N events)
    let label_times: BTreeSet<i64> = td.state_changes.iter().map(|sc| sc.time).collect();
    let label_ticks = build_time_ticks(&label_times.into_iter().collect::<Vec<_>>(), &time_to_x);

    let mut time_axis = TimingTimeAxis {
        y: axis_y,
        grid_ticks,
        ticks: label_ticks,
    };

    // --- Chart border bounds ---
    let mut chart_left = MARGIN;
    let mut chart_right = chart_x + chart_width + 5.0;
    let mut chart_top = MARGIN;

    // --- Total dimensions ---
    let mut notes = layout_notes(td, &track_rect_map, chart_x, chart_width, axis_y);
    let mut min_x = MARGIN;
    let mut min_y = MARGIN;
    let mut total_width = chart_right;
    let mut total_height = axis_y + axis_lh + MARGIN_RIGHT_BOTTOM;
    for note in &notes {
        min_x = min_x.min(note.x);
        min_y = min_y.min(note.y);
        total_width = total_width.max(note.x + note.width);
        total_height = total_height.max(note.y + note.height);
    }

    let shift_x = if min_x < MARGIN { MARGIN - min_x } else { 0.0 };
    let shift_y = if min_y < MARGIN { MARGIN - min_y } else { 0.0 };

    if shift_x > 0.0 || shift_y > 0.0 {
        for track in &mut tracks {
            track.y += shift_y;
            for segment in &mut track.segments {
                segment.x_start += shift_x;
                segment.x_end += shift_x;
                segment.y += shift_y;
            }
        }
        for message in &mut messages {
            message.from_x += shift_x;
            message.to_x += shift_x;
            message.from_y += shift_y;
            message.to_y += shift_y;
        }
        for constraint in &mut constraints {
            constraint.x_start += shift_x;
            constraint.x_end += shift_x;
            constraint.y += shift_y;
        }
        for tick in &mut time_axis.grid_ticks {
            tick.x += shift_x;
        }
        for tick in &mut time_axis.ticks {
            tick.x += shift_x;
        }
        time_axis.y += shift_y;
        chart_left += shift_x;
        chart_right += shift_x;
        chart_top += shift_y;
        for note in &mut notes {
            note.x += shift_x;
            note.y += shift_y;
            if let Some((x1, y1, x2, y2)) = note.connector.as_mut() {
                *x1 += shift_x;
                *x2 += shift_x;
                *y1 += shift_y;
                *y2 += shift_y;
            }
        }
        total_width += shift_x;
        total_height += shift_y;
    }

    total_width += MARGIN_RIGHT_BOTTOM;

    tm_debug!("layout_timing done: {total_width:.0}x{total_height:.0}");

    Ok(TimingLayout {
        tracks,
        messages,
        constraints,
        notes,
        time_axis,
        width: total_width,
        height: total_height,
        chart_left,
        chart_right,
        chart_top,
        name_font_size,
        state_font_size,
        arrow_font_size,
        constraint_font_size,
        axis_font_size,
    })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Collect all unique absolute times referenced in the diagram.
fn collect_all_times(td: &TimingDiagram) -> Vec<i64> {
    let mut times = BTreeSet::new();
    for sc in &td.state_changes {
        times.insert(sc.time);
    }
    for msg in &td.messages {
        times.insert(msg.from_time);
        times.insert(msg.to_time);
    }
    for c in &td.constraints {
        times.insert(c.start_time);
        times.insert(c.end_time);
    }
    times.into_iter().collect()
}

/// Return (min, max) of the collected times, defaulting to (0, 0).
fn time_range(times: &[i64]) -> (i64, i64) {
    if times.is_empty() {
        return (0, 0);
    }
    let min = *times.first().unwrap();
    let max = *times.last().unwrap();
    (min, max)
}

/// Collect distinct state names per participant, maintaining insertion order.
fn collect_states(td: &TimingDiagram) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for sc in &td.state_changes {
        let entry = map.entry(sc.participant.clone()).or_default();
        if !entry.contains(&sc.state) {
            entry.push(sc.state.clone());
        }
    }
    map
}

fn concise_ribbon_center(track_y: f64, track_height: f64) -> f64 {
    track_y + track_height - (CONCISE_BOTTOM_MARGIN + CONCISE_RIBBON_HEIGHT * 0.5)
}

fn concise_ribbon_top(track_y: f64, track_height: f64) -> f64 {
    concise_ribbon_center(track_y, track_height) - CONCISE_RIBBON_HEIGHT * 0.5
}

fn projection_ys(track: &TimingTrackLayout, changes: &[(i64, String)], tick: i64) -> Vec<f64> {
    if changes.is_empty() {
        return Vec::new();
    }

    if !track.is_robust {
        let center_y = concise_ribbon_center(track.y, track.height);
        if changes.iter().any(|(when, _)| *when == tick) {
            return vec![center_y];
        }
        return vec![
            center_y - CONCISE_RIBBON_HEIGHT * 0.5,
            center_y + CONCISE_RIBBON_HEIGHT * 0.5,
        ];
    }

    let mut state_y: HashMap<&str, f64> = HashMap::new();
    for segment in &track.segments {
        state_y.entry(segment.state.as_str()).or_insert(segment.y);
    }
    let resolve = |state: &str| state_y.get(state).copied();

    if tick == changes[0].0 {
        return resolve(&changes[0].1).into_iter().collect();
    }
    for i in 1..changes.len() {
        if tick == changes[i].0 {
            let mut points = Vec::new();
            if let Some(y) = resolve(&changes[i - 1].1) {
                points.push(y);
            }
            if let Some(y) = resolve(&changes[i].1) {
                if points
                    .last()
                    .is_none_or(|last| (*last - y).abs() > f64::EPSILON)
                {
                    points.push(y);
                }
            }
            return points;
        }
        if tick < changes[i].0 {
            return resolve(&changes[i - 1].1).into_iter().collect();
        }
    }

    resolve(&changes[changes.len() - 1].1).into_iter().collect()
}

fn shortest_projection_pair(
    from_x: f64,
    from_ys: &[f64],
    to_x: f64,
    to_ys: &[f64],
) -> Option<((f64, f64), (f64, f64))> {
    type Candidate = ((f64, f64), (f64, f64), f64);
    let mut best: Option<Candidate> = None;
    for &from_y in from_ys {
        for &to_y in to_ys {
            let dx = to_x - from_x;
            let dy = to_y - from_y;
            let dist2 = dx * dx + dy * dy;
            match best {
                Some((_, _, best_dist2)) if dist2 >= best_dist2 => {}
                _ => best = Some(((from_x, from_y), (to_x, to_y), dist2)),
            }
        }
    }
    best.map(|(from, to, _)| (from, to))
}

fn note_size(text: &str) -> (f64, f64) {
    let plain = text
        .replace("\\n", "\n")
        .replace(super::NEWLINE_CHAR, "\n");
    let lines: Vec<&str> = plain.lines().collect();
    let max_width = lines
        .iter()
        .map(|line| font_metrics::text_width(line, "SansSerif", FONT_SIZE, false, false))
        .fold(0.0_f64, f64::max);
    let width = (max_width + 2.0 * NOTE_PAD_H).max(MIN_NOTE_WIDTH);
    let height = (lines.len().max(1) as f64 * 16.0 + 2.0 * NOTE_PAD_V).max(MIN_NOTE_HEIGHT);
    (width, height)
}

fn layout_notes(
    td: &TimingDiagram,
    track_rects: &HashMap<String, (f64, f64, f64, f64)>,
    chart_x: f64,
    _chart_width: f64,
    axis_y: f64,
) -> Vec<TimingNoteLayout> {
    let mut participant_rects = track_rects.clone();
    for participant in &td.participants {
        if let Some(rect) = track_rects.get(participant.id()).copied() {
            participant_rects.insert(participant.name.clone(), rect);
        }
    }

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut notes = Vec::new();
    for note in &td.notes {
        let (width, height) = note_size(&note.text);
        let key = format!(
            "{}:{}",
            note.target.as_deref().unwrap_or("_"),
            note.position
        );
        let stack_index = {
            let count = counts.entry(key).or_insert(0);
            let current = *count as f64;
            *count += 1;
            current
        };
        let target_rect = note
            .target
            .as_ref()
            .and_then(|target| participant_rects.get(target).copied());

        let (x, y, connector) = if let Some((tx, ty, tw, th)) = target_rect {
            let cx = tx + tw / 2.0;
            let cy = ty + th / 2.0;
            match note.position.as_str() {
                "left" => {
                    let x = tx - NOTE_GAP - width;
                    let y = ty + stack_index * (height + NOTE_GAP);
                    (x, y, Some((tx, cy, x + width, y + height / 2.0)))
                }
                "bottom" => {
                    let x = cx - width / 2.0 + stack_index * (NOTE_GAP + 20.0);
                    let y = ty + th + NOTE_GAP;
                    (x, y, Some((cx, ty + th, x + width / 2.0, y)))
                }
                "right" => {
                    let x = tx + tw + NOTE_GAP;
                    let y = ty + stack_index * (height + NOTE_GAP);
                    (x, y, Some((tx + tw, cy, x, y + height / 2.0)))
                }
                _ => {
                    let x = cx - width / 2.0 + stack_index * (NOTE_GAP + 20.0);
                    let y = ty - NOTE_GAP - height;
                    (x, y, Some((cx, ty, x + width / 2.0, y + height)))
                }
            }
        } else {
            let x = chart_x + stack_index * (width + NOTE_GAP);
            let y = MARGIN.max(axis_y - 80.0);
            (x, y, None)
        };

        notes.push(TimingNoteLayout {
            text: note.text.clone(),
            x,
            y,
            width,
            height,
            connector,
        });
    }
    notes
}

fn compute_tick_interval(time_span: f64) -> f64 {
    if time_span <= 0.0 {
        return 1.0;
    }
    let mag = 10.0_f64.powf(time_span.log10().floor());
    let r = time_span / mag;
    if r <= 2.0 {
        mag / 5.0
    } else if r <= 5.0 {
        mag / 2.0
    } else {
        mag
    }
}

/// Build evenly-spaced grid ticks from time_min to chart_time_max at tick_interval.
fn build_grid_ticks(
    time_min: i64,
    chart_time_max: i64,
    tick_interval: f64,
    time_to_x: &dyn Fn(i64) -> f64,
) -> Vec<TimingTick> {
    let mut ticks = Vec::new();
    let mut t = time_min as f64;
    while t <= chart_time_max as f64 + 0.5 {
        let ti = t.round() as i64;
        ticks.push(TimingTick {
            x: time_to_x(ti),
            label: ti.to_string(),
        });
        t += tick_interval;
    }
    ticks
}

/// Build tick marks for the time axis from the collected time points.
fn build_time_ticks(times: &[i64], time_to_x: &dyn Fn(i64) -> f64) -> Vec<TimingTick> {
    times
        .iter()
        .map(|&t| TimingTick {
            x: time_to_x(t),
            label: t.to_string(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
