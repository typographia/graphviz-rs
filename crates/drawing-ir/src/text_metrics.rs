//! Shared deterministic text measurement service (T-100, GOAL.md SC-A7).
//!
//! Frontends and layout engines must not each invent a character-count label
//! heuristic.  A [`TextMetrics`] backend owns the actual font metrics for one
//! profile (Graphviz's `textspan` estimator, d2, mermaid, ...); frontends call
//! it through [`MemoizedMetrics`], which keys results by the complete
//! [`FontSpec`] and the exact text.
//!
//! The service is pure and engine-independent: no clocks, no global cache, no
//! external dependencies, no `unsafe`.  A [`FontSpec`] compares and hashes by
//! the IEEE-754 bit pattern of its size so two runs always see the same memo
//! key.  Constructing a spec through [`FontSpec::new`] rejects non-finite and
//! negative sizes explicitly; backends additionally normalize such sizes to
//! zero so a hand-built struct cannot produce a non-deterministic result.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt;

/// Font identity for a measurement request.
///
/// `Eq`, `Ord` and `Hash` are implemented manually: `f64` is compared by
/// `to_bits`, so the ordering is total and deterministic.  The fields are
/// public for call sites that already validated their inputs, but
/// [`FontSpec::new`] is the checked constructor.
#[derive(Clone, Debug)]
pub struct FontSpec {
    pub family: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
}

/// Why a [`FontSpec`] could not be constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontSpecError {
    /// The family name is empty; a backend cannot resolve it deterministically.
    EmptyFamily,
    /// `size` was NaN or infinite.
    NonFiniteSize,
    /// `size` was negative.
    NegativeSize,
}

impl fmt::Display for FontSpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFamily => f.write_str("font family must not be empty"),
            Self::NonFiniteSize => f.write_str("font size must be finite"),
            Self::NegativeSize => f.write_str("font size must not be negative"),
        }
    }
}

impl std::error::Error for FontSpecError {}

impl FontSpec {
    /// Checked constructor.  A zero size is allowed; `-0.0` is normalized to
    /// `0.0` so the bit-pattern key is canonical.
    pub fn new(
        family: impl Into<String>,
        size: f64,
        bold: bool,
        italic: bool,
    ) -> Result<Self, FontSpecError> {
        let family = family.into();
        if family.is_empty() {
            return Err(FontSpecError::EmptyFamily);
        }
        if !size.is_finite() {
            return Err(FontSpecError::NonFiniteSize);
        }
        if size < 0.0 {
            return Err(FontSpecError::NegativeSize);
        }
        Ok(Self {
            family,
            size: canonical_zero(size),
            bold,
            italic,
        })
    }

    /// Size that a backend may safely scale by.  Non-finite and negative
    /// values are normalized to zero explicitly.
    pub fn normalized_size(&self) -> f64 {
        if self.size.is_finite() && self.size >= 0.0 {
            canonical_zero(self.size)
        } else {
            0.0
        }
    }
}

fn canonical_zero(size: f64) -> f64 {
    if size == 0.0 { 0.0 } else { size }
}

impl PartialEq for FontSpec {
    fn eq(&self, other: &Self) -> bool {
        self.family == other.family
            && self.size.to_bits() == other.size.to_bits()
            && self.bold == other.bold
            && self.italic == other.italic
    }
}

impl Eq for FontSpec {}

impl PartialOrd for FontSpec {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(Ord::cmp(self, other))
    }
}

impl Ord for FontSpec {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.family
            .cmp(&other.family)
            .then_with(|| self.size.to_bits().cmp(&other.size.to_bits()))
            .then_with(|| self.bold.cmp(&other.bold))
            .then_with(|| self.italic.cmp(&other.italic))
    }
}

impl std::hash::Hash for FontSpec {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.family.hash(state);
        self.size.to_bits().hash(state);
        self.bold.hash(state);
        self.italic.hash(state);
    }
}

/// Result of measuring one text run in one font.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextMeasurement {
    /// Advance width of the text.
    pub width: f64,
    /// Height of the line box (font size times the backend line spacing).
    pub height: f64,
    /// Distance from the top of the line box to the text baseline.
    pub ascent: f64,
    /// Baseline offset from the vertical center of the line box.
    pub baseline_offset: f64,
}

impl TextMeasurement {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
        ascent: 0.0,
        baseline_offset: 0.0,
    };

    /// Whether every component is finite.
    pub fn is_finite(&self) -> bool {
        self.width.is_finite()
            && self.height.is_finite()
            && self.ascent.is_finite()
            && self.baseline_offset.is_finite()
    }
}

/// A font-metrics backend for one profile.
pub trait TextMetrics {
    /// Measure `text` as a single run in `font`.
    fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement;
}

/// Content-addressed memo around a [`TextMetrics`] backend.
///
/// The cache key is the full [`FontSpec`] (family, size bits, bold, italic)
/// plus the exact text.  There is no global cache: one instance belongs to one
/// pipeline run, which keeps determinism arguments local.
pub struct MemoizedMetrics<M: TextMetrics> {
    inner: M,
    memo: RefCell<BTreeMap<(FontSpec, String), TextMeasurement>>,
    hits: Cell<u64>,
    misses: Cell<u64>,
}

impl<M: TextMetrics> MemoizedMetrics<M> {
    pub fn new(inner: M) -> Self {
        Self {
            inner,
            memo: RefCell::new(BTreeMap::new()),
            hits: Cell::new(0),
            misses: Cell::new(0),
        }
    }

    /// Number of lookups served from the memo.
    pub fn hits(&self) -> u64 {
        self.hits.get()
    }

    /// Number of lookups that reached the backend.
    pub fn misses(&self) -> u64 {
        self.misses.get()
    }

    /// Total number of lookups (hits + misses).
    pub fn measure_count(&self) -> u64 {
        self.hits.get() + self.misses.get()
    }

    /// Number of cached `(font, text)` entries.
    pub fn len(&self) -> usize {
        self.memo.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.memo.borrow().is_empty()
    }

    /// Drop every memoized result and reset the counters.
    pub fn clear(&self) {
        self.memo.borrow_mut().clear();
        self.hits.set(0);
        self.misses.set(0);
    }

    pub fn inner(&self) -> &M {
        &self.inner
    }

    pub fn into_inner(self) -> M {
        self.inner
    }
}

impl<M: TextMetrics + Default> Default for MemoizedMetrics<M> {
    fn default() -> Self {
        Self::new(M::default())
    }
}

impl<M: TextMetrics> TextMetrics for MemoizedMetrics<M> {
    fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement {
        let key = (font.clone(), text.to_owned());
        if let Some(cached) = self.memo.borrow().get(&key).copied() {
            self.hits.set(self.hits.get() + 1);
            return cached;
        }
        let measured = self.inner.measure(text, font);
        self.memo.borrow_mut().insert(key, measured);
        self.misses.set(self.misses.get() + 1);
        measured
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct CountingMetrics {
        calls: Cell<u64>,
    }

    impl TextMetrics for CountingMetrics {
        fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement {
            self.calls.set(self.calls.get() + 1);
            let size = font.normalized_size();
            let mut width = text.chars().count() as f64 * size;
            if font.bold {
                width += 1.0;
            }
            if font.italic {
                width += 0.5;
            }
            TextMeasurement {
                width,
                height: size,
                ascent: size,
                baseline_offset: 0.0,
            }
        }
    }

    fn font(size: f64) -> FontSpec {
        FontSpec::new("Test Sans", size, false, false).expect("valid font")
    }

    #[test]
    fn identical_requests_hit_the_memo_once() {
        let memo = MemoizedMetrics::new(CountingMetrics::default());
        let spec = font(12.0);
        let first = memo.measure("hello", &spec);
        let second = memo.measure("hello", &spec);
        assert_eq!(first, second);
        assert_eq!(memo.misses(), 1);
        assert_eq!(memo.hits(), 1);
        assert_eq!(memo.measure_count(), 2);
        assert_eq!(memo.inner().calls.get(), 1);
        assert_eq!(memo.len(), 1);
    }

    #[test]
    fn text_size_and_style_all_miss() {
        let memo = MemoizedMetrics::new(CountingMetrics::default());
        let spec = font(12.0);
        memo.measure("hello", &spec);
        memo.measure("world", &spec);
        memo.measure("hello", &font(14.0));
        let bold = FontSpec::new("Test Sans", 12.0, true, false).expect("valid font");
        memo.measure("hello", &bold);
        let italic = FontSpec::new("Test Sans", 12.0, false, true).expect("valid font");
        memo.measure("hello", &italic);
        assert_eq!(memo.misses(), 5);
        assert_eq!(memo.hits(), 0);
        assert_eq!(memo.inner().calls.get(), 5);
        assert_eq!(memo.len(), 5);
    }

    #[test]
    fn bold_and_italic_are_distinct_keys_and_results() {
        let memo = MemoizedMetrics::new(CountingMetrics::default());
        let plain = font(10.0);
        let bold = FontSpec::new("Test Sans", 10.0, true, false).expect("valid font");
        let italic = FontSpec::new("Test Sans", 10.0, false, true).expect("valid font");
        let a = memo.measure("x", &plain);
        let b = memo.measure("x", &bold);
        let c = memo.measure("x", &italic);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
        assert_eq!(memo.len(), 3);
    }

    #[test]
    fn empty_and_unicode_text_are_keyed_exactly() {
        let memo = MemoizedMetrics::new(CountingMetrics::default());
        let spec = font(8.0);
        let empty = memo.measure("", &spec);
        assert_eq!(empty.width, 0.0);
        let cafe = memo.measure("café", &spec);
        let decomposed = memo.measure("cafe\u{301}", &spec);
        let escaped = memo.measure("caf\\u{e9}", &spec);
        assert_ne!(cafe, decomposed);
        assert_ne!(cafe, escaped);
        assert_eq!(memo.measure("café", &spec), cafe);
        assert_eq!(memo.misses(), 4);
        assert_eq!(memo.hits(), 1);
    }

    #[test]
    fn result_is_deterministic_across_instances() {
        let spec = font(11.5);
        let a = MemoizedMetrics::new(CountingMetrics::default());
        let b = MemoizedMetrics::new(CountingMetrics::default());
        let text = "deterministic ✓";
        assert_eq!(a.measure(text, &spec), b.measure(text, &spec));
        assert_eq!(a.measure(text, &spec), a.measure(text, &spec));
    }

    #[test]
    fn memo_is_isolated_per_instance() {
        let spec = font(12.0);
        let a = MemoizedMetrics::new(CountingMetrics::default());
        let b = MemoizedMetrics::new(CountingMetrics::default());
        a.measure("shared", &spec);
        a.measure("shared", &spec);
        b.measure("shared", &spec);
        assert_eq!(a.inner().calls.get(), 1);
        assert_eq!(b.inner().calls.get(), 1);
        assert_eq!(a.hits(), 1);
        assert_eq!(b.hits(), 0);
    }

    #[test]
    fn clear_resets_memo_and_counters() {
        let memo = MemoizedMetrics::new(CountingMetrics::default());
        let spec = font(12.0);
        memo.measure("x", &spec);
        memo.measure("x", &spec);
        memo.clear();
        assert!(memo.is_empty());
        assert_eq!(memo.hits(), 0);
        assert_eq!(memo.misses(), 0);
        memo.measure("x", &spec);
        assert_eq!(memo.inner().calls.get(), 2);
    }

    #[test]
    fn non_finite_and_negative_sizes_are_rejected_or_normalized() {
        assert_eq!(
            FontSpec::new("Test", f64::NAN, false, false),
            Err(FontSpecError::NonFiniteSize)
        );
        assert_eq!(
            FontSpec::new("Test", f64::INFINITY, false, false),
            Err(FontSpecError::NonFiniteSize)
        );
        assert_eq!(
            FontSpec::new("Test", -1.0, false, false),
            Err(FontSpecError::NegativeSize)
        );
        assert_eq!(
            FontSpec::new("", 12.0, false, false),
            Err(FontSpecError::EmptyFamily)
        );
        assert_eq!(FontSpec::new("Test", -0.0, false, false).unwrap().size, 0.0);
        let hand_built = FontSpec {
            family: "Test".to_string(),
            size: f64::NAN,
            bold: false,
            italic: false,
        };
        assert_eq!(hand_built.normalized_size(), 0.0);
    }
}
