//! Graphviz-profile text metrics backend (T-100).
//!
//! [`GraphvizTextMetrics`] adapts the existing `common/textspan.rs` estimator
//! to the shared [`drawing_ir::text_metrics::TextMetrics`] service.  It is the
//! `graphviz` profile backend: the same font-family LUT, bold/italic variants
//! and line spacing as the label pipeline, so a measurement taken through the
//! service matches `textspan_size` exactly.
//!
//! Size scaling is explicit: the estimator returns a width in em units at
//! 1pt, which is multiplied by the requested point size; line height is the
//! point size times [`LINESPACING`].

use crate::common::textspan::{LINESPACING, estimate_text_width_1pt};
use drawing_ir::text_metrics::{FontSpec, TextMeasurement, TextMetrics};

/// Graphviz's default family, used when a caller hands over an empty name.
pub const DEFAULT_FONT_FAMILY: &str = "Times-Roman";

/// `textspan`-based backend for the Graphviz profile.
#[derive(Clone, Copy, Debug, Default)]
pub struct GraphvizTextMetrics;

impl TextMetrics for GraphvizTextMetrics {
    fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement {
        let size = font.normalized_size();
        let family = if font.family.is_empty() {
            DEFAULT_FONT_FAMILY
        } else {
            font.family.as_str()
        };
        let width = size * estimate_text_width_1pt(family, text, font.bold, font.italic);
        TextMeasurement {
            width,
            height: size * LINESPACING,
            ascent: size,
            baseline_offset: 0.1 * size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::textspan::{Font, HTML_BF, HTML_IF, textspan_size};
    use drawing_ir::text_metrics::MemoizedMetrics;

    fn spec(family: &str, size: f64, bold: bool, italic: bool) -> FontSpec {
        FontSpec::new(family, size, bold, italic).expect("valid font spec")
    }

    fn flags(bold: bool, italic: bool) -> u32 {
        let mut flags = 0;
        if bold {
            flags |= HTML_BF;
        }
        if italic {
            flags |= HTML_IF;
        }
        flags
    }

    #[test]
    fn agrees_with_direct_textspan_estimator_exactly() {
        let cases = [
            ("Times-Roman", 10.0, false, false, "hello"),
            ("Times-Roman", 14.0, true, false, "Bold label"),
            ("Times-Roman", 9.5, false, true, "Italic label"),
            ("Helvetica", 12.0, true, true, "Bold italic"),
            ("Courier", 8.0, false, false, "monospace"),
            ("Arial", 11.0, false, false, ""),
            ("Arial", 11.0, false, false, "café ✓"),
        ];
        for (family, size, bold, italic, text) in cases {
            let direct = textspan_size(
                text,
                &Font {
                    name: family.to_string(),
                    size,
                    flags: flags(bold, italic),
                },
            );
            let measured = GraphvizTextMetrics.measure(text, &spec(family, size, bold, italic));
            assert_eq!(measured.width, direct.size.0, "{family} {text:?}");
            assert_eq!(measured.height, direct.size.1, "{family} {text:?}");
            assert_eq!(measured.ascent, direct.yoffset_layout, "{family} {text:?}");
            assert_eq!(
                measured.baseline_offset, direct.yoffset_centerline,
                "{family} {text:?}"
            );
        }
    }

    #[test]
    fn size_scaling_is_explicit() {
        let small =
            GraphvizTextMetrics.measure("Hello World", &spec("Times-Roman", 10.0, false, false));
        let big =
            GraphvizTextMetrics.measure("Hello World", &spec("Times-Roman", 20.0, false, false));
        assert_eq!(big.width, small.width * 2.0);
        assert_eq!(big.height, small.height * 2.0);
        assert_eq!(big.ascent, small.ascent * 2.0);
        assert_eq!(big.baseline_offset, small.baseline_offset * 2.0);
    }

    #[test]
    fn bold_and_italic_change_the_result() {
        let plain =
            GraphvizTextMetrics.measure("wide label", &spec("Times-Roman", 12.0, false, false));
        let bold =
            GraphvizTextMetrics.measure("wide label", &spec("Times-Roman", 12.0, true, false));
        let italic =
            GraphvizTextMetrics.measure("wide label", &spec("Times-Roman", 12.0, false, true));
        assert_ne!(plain, bold);
        assert_ne!(plain, italic);
        assert_ne!(bold, italic);
    }

    #[test]
    fn empty_and_unicode_text_are_deterministic() {
        let font = spec("Times-Roman", 12.0, false, false);
        let empty = GraphvizTextMetrics.measure("", &font);
        assert_eq!(empty.width, 0.0);
        assert_eq!(empty.height, 12.0 * LINESPACING);
        let a = GraphvizTextMetrics.measure("café", &font);
        let b = GraphvizTextMetrics.measure("café", &font);
        assert_eq!(a, b);
        assert!(a.is_finite() && a.width > 0.0);
        let escaped = GraphvizTextMetrics.measure("caf\\u{e9}", &font);
        assert_ne!(a, escaped, "exact text, not an escape form, is the key");
    }

    #[test]
    fn non_finite_font_size_normalizes_to_zero() {
        let font = FontSpec {
            family: "Times-Roman".to_string(),
            size: f64::NAN,
            bold: false,
            italic: false,
        };
        let measured = GraphvizTextMetrics.measure("hello", &font);
        assert_eq!(measured, TextMeasurement::ZERO);
    }

    #[test]
    fn memoized_graphviz_backend_reuses_identical_requests() {
        let memo = MemoizedMetrics::new(GraphvizTextMetrics);
        let font = spec("Times-Roman", 12.0, true, false);
        let first = memo.measure("Hello", &font);
        let second = memo.measure("Hello", &font);
        assert_eq!(first, second);
        assert_eq!(memo.hits(), 1);
        assert_eq!(memo.misses(), 1);
        memo.measure("Hello", &spec("Times-Roman", 13.0, true, false));
        memo.measure("Hello", &spec("Times-Roman", 12.0, false, false));
        assert_eq!(memo.hits(), 1);
        assert_eq!(memo.misses(), 3);
    }
}
