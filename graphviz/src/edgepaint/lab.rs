//! `lib/edgepaint/lab.c` — CIEXYZ/CIELAB/RGB conversion and LAB gamut blending.
use super::lab_gamut::LAB_GAMUT_DATA;
use super::palette::color_palettes_get;
use crate::layout::sfdp::quadtree::QuadTree;
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ColorRgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ColorXyz {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ColorLab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}
pub(crate) const XYZ_EPSILON: f64 = 216.0 / 24389.0;
pub(crate) const XYZ_KAPPA: f64 = 24389.0 / 27.0;
fn pivot_xyz(n: f64) -> f64 {
    if n > XYZ_EPSILON {
        n.powf(1.0 / 3.0)
    } else {
        (XYZ_KAPPA * n + 16.0) / 116.0
    }
}
fn pivot_rgb(n: f64) -> f64 {
    if n > 0.04045 {
        100.0 * ((n + 0.055) / 1.055).powf(2.4)
    } else {
        100.0 * n / 12.92
    }
}
pub(crate) fn rgb2xyz(color: ColorRgb) -> ColorXyz {
    let r = pivot_rgb(color.r / 255.0);
    let g = pivot_rgb(color.g / 255.0);
    let b = pivot_rgb(color.b / 255.0);
    ColorXyz {
        x: r * 0.4124 + g * 0.3576 + b * 0.1805,
        y: r * 0.2126 + g * 0.7152 + b * 0.0722,
        z: r * 0.0193 + g * 0.1192 + b * 0.9505,
    }
}
pub(crate) fn rgb2lab(color: ColorRgb) -> ColorLab {
    let xyz = rgb2xyz(color);
    let x = pivot_xyz(xyz.x / 95.047);
    let y = pivot_xyz(xyz.y / 100.0);
    let z = pivot_xyz(xyz.z / 108.883);
    let l = {
        let v = 116.0 * y - 16.0;
        if v > 0.0 { v } else { 0.0 }
    };
    ColorLab {
        l,
        a: 500.0 * (x - y),
        b: 200.0 * (y - z),
    }
}
pub(crate) fn lab2rgb(color: ColorLab) -> ColorRgb {
    let y = (color.l + 16.0) / 116.0;
    let x = color.a / 500.0 + y;
    let z = y - color.b / 200.0;
    let x3 = x.powf(3.0);
    let t1 = if x3 > XYZ_EPSILON {
        x3
    } else {
        (x - 16.0 / 116.0) / 7.787
    };
    let t2 = if color.l > XYZ_KAPPA * XYZ_EPSILON {
        ((color.l + 16.0) / 116.0).powf(3.0)
    } else {
        color.l / XYZ_KAPPA
    };
    let z3 = z.powf(3.0);
    let t3 = if z3 > XYZ_EPSILON {
        z3
    } else {
        (z - 16.0 / 116.0) / 7.787
    };
    let xyz = ColorXyz {
        x: 95.047 * t1,
        y: 100.0 * t2,
        z: 108.883 * t3,
    };
    xyz2rgb(xyz)
}
pub(crate) fn xyz2rgb(color: ColorXyz) -> ColorRgb {
    let x = color.x / 100.0;
    let y = color.y / 100.0;
    let z = color.z / 100.0;
    let mut r = x * 3.2406 + y * (-1.5372) + z * (-0.4986);
    let mut g = x * (-0.9689) + y * 1.8758 + z * 0.0415;
    let mut b = x * 0.0557 + y * (-0.2040) + z * 1.0570;
    if r > 0.0031308 {
        r = 1.055 * r.powf(1.0 / 2.4) - 0.055;
    } else {
        r *= 12.92;
    }
    if g > 0.0031308 {
        g = 1.055 * g.powf(1.0 / 2.4) - 0.055;
    } else {
        g *= 12.92;
    }
    if b > 0.0031308 {
        b = 1.055 * b.powf(1.0 / 2.4) - 0.055;
    } else {
        b *= 12.92;
    }
    r = if r < 0.0 { 0.0 } else { r };
    r = if r * 255.0 > 255.0 { 255.0 } else { r * 255.0 };
    g = if g < 0.0 { 0.0 } else { g };
    g = if g * 255.0 > 255.0 { 255.0 } else { g * 255.0 };
    b = if b < 0.0 { 0.0 } else { b };
    b = if b * 255.0 > 255.0 { 255.0 } else { b * 255.0 };
    ColorRgb { r, g, b }
}
pub(crate) fn lab2rgb_real_01(color: &mut [f64]) {
    let lab = ColorLab {
        l: color[0],
        a: color[1],
        b: color[2],
    };
    let rgb = lab2rgb(lab);
    color[0] = rgb.r / 255.0;
    color[1] = rgb.g / 255.0;
    color[2] = rgb.b / 255.0;
}
/// Return the LAB gamut points for the inclusive lightness range `[l1, l2]`.
pub(crate) fn lab_gamut(lightness: &[i32; 2]) -> Vec<f64> {
    let mut l1 = lightness[0];
    let mut l2 = lightness[1];
    if l1 < 0 {
        l1 = 0;
    }
    if l2 > 100 {
        l2 = 100;
    }
    if l1 > l2 {
        l1 = l2;
    }
    let mut points: Vec<f64> = Vec::new();
    for chunk in LAB_GAMUT_DATA.as_chunks::<4>().0 {
        let l = chunk[0] as i32;
        if l < l1 || l > l2 {
            continue;
        }
        let a = chunk[1];
        let mut b = chunk[2] as i32;
        let b_upper = chunk[3] as i32;
        while b <= b_upper {
            points.push(l as f64);
            points.push(a as f64);
            points.push(b as f64);
            b += 1;
        }
    }
    points
}
pub(crate) fn lab_gamut_quadtree(lightness: &[i32; 2], max_qtree_level: i32) -> Option<QuadTree> {
    let points = lab_gamut(lightness);
    if points.is_empty() {
        return None;
    }
    Some(QuadTree::new_from_point_list(3, &points, max_qtree_level))
}
fn lab_dist(x: ColorLab, y: ColorLab) -> f64 {
    ((x.l - y.l) * (x.l - y.l) + (x.a - y.a) * (x.a - y.a) + (x.b - y.b) * (x.b - y.b)).sqrt()
}
fn lab_interpolate(lab1: ColorLab, lab2: ColorLab, t: f64) -> ColorLab {
    ColorLab {
        l: lab1.l + t * (lab2.l - lab1.l),
        a: lab1.a + t * (lab2.a - lab1.a),
        b: lab1.b + t * (lab2.b - lab1.b),
    }
}
pub(crate) fn color_blend_rgb2lab(color_list: &str, maxpoints: i32) -> Option<Vec<f64>> {
    if maxpoints <= 0 {
        return None;
    }
    let list = color_palettes_get(color_list).unwrap_or(color_list);
    let mut labs: Vec<ColorLab> = Vec::new();
    for segment in list.split(',') {
        let Some(rest) = segment.strip_prefix('#') else {
            break;
        };
        let bytes = rest.as_bytes();
        let parse = |offset: usize| -> Option<u32> {
            if offset + 2 > bytes.len() {
                return None;
            }
            let hi = (bytes[offset] as char).to_digit(16)?;
            let lo = (bytes[offset + 1] as char).to_digit(16)?;
            Some(hi * 16 + lo)
        };
        let (Some(r), Some(g), Some(b)) = (parse(0), parse(2), parse(4)) else {
            break;
        };
        labs.push(rgb2lab(ColorRgb {
            r: r as f64,
            g: g as f64,
            b: b as f64,
        }));
    }
    if labs.is_empty() {
        return None;
    }
    let nc = labs.len();
    let mut dists = vec![0.0f64; nc];
    for i in 0..nc - 1 {
        dists[i + 1] = lab_dist(labs[i], labs[i + 1]);
    }
    for i in 0..nc - 1 {
        dists[i + 1] += dists[i];
    }
    let m = maxpoints as usize;
    let mut colors = vec![0.0f64; m * 3];
    if maxpoints == 1 {
        colors[0] = labs[0].l;
        colors[1] = labs[0].a;
        colors[2] = labs[0].b;
    } else {
        let step = dists[nc - 1] / (maxpoints as f64 - 1.0);
        let mut ii = 0usize;
        let mut jj = 0usize;
        let mut dist_current = 0.0f64;
        while jj < nc - 1 && dists[jj] < dists[ii] + step {
            jj += 1;
        }
        for i in 0..m {
            let denom = (dists[jj] - dists[ii]).max(0.001);
            let t = (dist_current - dists[ii]) / denom;
            let lab = lab_interpolate(labs[ii], labs[jj], t);
            colors[i * 3] = lab.l;
            colors[i * 3 + 1] = lab.a;
            colors[i * 3 + 2] = lab.b;
            dist_current += step;
            if dist_current > dists[jj] {
                ii = jj;
            }
            while jj < nc - 1 && dists[jj] < dists[ii] + step {
                jj += 1;
            }
        }
    }
    Some(colors)
}
