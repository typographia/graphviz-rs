//! PlantUML handwritten geometry helpers.

pub(crate) struct JavaRandom {
    seed: i64,
}

impl JavaRandom {
    const MULTIPLIER: i64 = 0x5DEECE66D;
    const INCREMENT: i64 = 0xB;
    const MASK: i64 = (1i64 << 48) - 1;

    pub(crate) fn new(seed: i64) -> Self {
        Self {
            seed: (seed ^ Self::MULTIPLIER) & Self::MASK,
        }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self
            .seed
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::INCREMENT))
            & Self::MASK;
        (self.seed >> (48 - bits)) as i32
    }

    pub(crate) fn next_double(&mut self) -> f64 {
        let hi = self.next(26) as i64;
        let lo = self.next(27) as i64;
        ((hi << 27) + lo) as f64 / ((1i64 << 53) as f64)
    }
}

pub(crate) enum HandPathSegment {
    MoveTo(f64, f64),
    LineTo(f64, f64),
}

pub(crate) struct HandJiggle {
    points: Vec<(f64, f64)>,
    start_x: f64,
    start_y: f64,
    variation: f64,
    rnd: JavaRandom,
}

impl HandJiggle {
    fn new(start_x: f64, start_y: f64, variation: f64, rnd: JavaRandom) -> Self {
        Self {
            points: vec![(start_x, start_y)],
            start_x,
            start_y,
            variation,
            rnd,
        }
    }

    fn line_to(&mut self, end_x: f64, end_y: f64) {
        let diff_x = (end_x - self.start_x).abs();
        let diff_y = (end_y - self.start_y).abs();
        let distance = (diff_x * diff_x + diff_y * diff_y).sqrt();
        if distance < 0.001 {
            return;
        }
        let mut segments = (distance / 10.0).round() as i32;
        let mut variation = self.variation;
        if segments < 5 {
            segments = 5;
            variation /= 3.0;
        }
        let step_x = (end_x - self.start_x).signum() * diff_x / segments as f64;
        let step_y = (end_y - self.start_y).signum() * diff_y / segments as f64;
        let fx = diff_x / distance;
        let fy = diff_y / distance;
        for step in 0..segments {
            let x = step_x * step as f64 + self.start_x;
            let y = step_y * step as f64 + self.start_y;
            let offset = (self.rnd.next_double() - 0.5) * variation;
            self.points.push((x - offset * fy, y - offset * fx));
        }
        self.points.push((end_x, end_y));
        self.start_x = end_x;
        self.start_y = end_y;
    }

    fn arc_to(&mut self, angle0: f64, angle1: f64, cx: f64, cy: f64, rx: f64, ry: f64) {
        let mid_angle = (angle0 + angle1) / 2.0;
        let mid = (
            cx + mid_angle.cos() * rx,
            cy + mid_angle.sin() * ry,
        );
        self.line_to(mid.0, mid.1);
        let end = (cx + angle1.cos() * rx, cy + angle1.sin() * ry);
        self.line_to(end.0, end.1);
    }

    fn to_path(&self) -> Vec<HandPathSegment> {
        self.points
            .iter()
            .enumerate()
            .map(|(index, &(x, y))| {
                if index == 0 {
                    HandPathSegment::MoveTo(x, y)
                } else {
                    HandPathSegment::LineTo(x, y)
                }
            })
            .collect()
    }
}

pub(crate) fn rect_to_hand_polygon(
    width: f64,
    height: f64,
    rx: f64,
    ry: f64,
) -> Vec<(f64, f64)> {
    let rx = (rx / 2.0).min(width / 2.0);
    let ry = (ry / 2.0).min(height / 2.0);
    let rng = JavaRandom::new(424242);
    if rx == 0.0 && ry == 0.0 {
        let mut jiggle = HandJiggle::new(0.0, 0.0, 1.5, rng);
        jiggle.line_to(width, 0.0);
        jiggle.line_to(width, height);
        jiggle.line_to(0.0, height);
        jiggle.line_to(0.0, 0.0);
        return jiggle.points.clone();
    }
    let mut jiggle = HandJiggle::new(rx, 0.0, 1.5, rng);
    jiggle.line_to(width - rx, 0.0);
    jiggle.arc_to(-std::f64::consts::FRAC_PI_2, 0.0, width - rx, ry, rx, ry);
    jiggle.line_to(width, height - ry);
    jiggle.arc_to(
        0.0,
        std::f64::consts::FRAC_PI_2,
        width - rx,
        height - ry,
        rx,
        ry,
    );
    jiggle.line_to(rx, height);
    jiggle.arc_to(
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
        rx,
        height - ry,
        rx,
        ry,
    );
    jiggle.line_to(0.0, ry);
    jiggle.arc_to(
        std::f64::consts::PI,
        3.0 * std::f64::consts::FRAC_PI_2,
        rx,
        ry,
        rx,
        ry,
    );
    jiggle.points.clone()
}

pub(crate) fn line_to_hand_path(end_x: f64, end_y: f64) -> Vec<HandPathSegment> {
    let mut jiggle = HandJiggle::new(0.0, 0.0, 2.0, JavaRandom::new(424242));
    jiggle.line_to(end_x, end_y);
    jiggle.to_path()
}

pub(crate) fn polygon_to_hand(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut jiggle = HandJiggle::new(points[0].0, points[0].1, 1.5, JavaRandom::new(424242));
    for &(x, y) in &points[1..] {
        jiggle.line_to(x, y);
    }
    jiggle.line_to(points[0].0, points[0].1);
    jiggle.points.clone()
}
