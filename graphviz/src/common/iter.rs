//! Size-compact iterator helpers.  These are `#[inline(always)]` loops so
//! each call expands to a direct loop instead of instantiating the generic
//! `Map`/`FromIterator`/`Extend` machinery for every closure type.
pub trait IteratorExt: Iterator + Sized {
    #[inline(always)]
    fn map_collect<B, F>(self, mut map: F) -> Vec<B>
    where
        F: FnMut(Self::Item) -> B,
    {
        let mut out = Vec::with_capacity(self.size_hint().0);
        for item in self {
            out.push(map(item));
        }
        out
    }

    #[inline(always)]
    fn map_collect_string<F>(self, mut map: F) -> String
    where
        F: FnMut(Self::Item) -> char,
    {
        let mut out = String::with_capacity(self.size_hint().0);
        for item in self {
            out.push(map(item));
        }
        out
    }

    #[inline(always)]
    fn filter_collect<F>(self, mut pred: F) -> Vec<Self::Item>
    where
        F: FnMut(&Self::Item) -> bool,
    {
        let mut out = Vec::with_capacity(self.size_hint().0);
        for item in self {
            if pred(&item) {
                out.push(item);
            }
        }
        out
    }

    #[inline(always)]
    fn filter_map_collect<B, F>(self, mut map: F) -> Vec<B>
    where
        F: FnMut(Self::Item) -> Option<B>,
    {
        let mut out = Vec::with_capacity(self.size_hint().0);
        for item in self {
            if let Some(value) = map(item) {
                out.push(value);
            }
        }
        out
    }

    #[inline(always)]
    fn flat_map_collect<B, I, F>(self, mut map: F) -> Vec<B>
    where
        F: FnMut(Self::Item) -> I,
        I: IntoIterator<Item = B>,
    {
        let mut out = Vec::new();
        for item in self {
            for value in map(item) {
                out.push(value);
            }
        }
        out
    }

    #[inline(always)]
    fn copied_collect<'a, T: Copy + 'a>(self) -> Vec<T>
    where
        Self: Iterator<Item = &'a T>,
    {
        let mut out = Vec::with_capacity(self.size_hint().0);
        for item in self {
            out.push(*item);
        }
        out
    }

    #[inline(always)]
    fn cloned_collect<'a, T: Clone + 'a>(self) -> Vec<T>
    where
        Self: Iterator<Item = &'a T>,
    {
        let mut out = Vec::with_capacity(self.size_hint().0);
        for item in self {
            out.push(item.clone());
        }
        out
    }

    #[inline(always)]
    fn collect_vec(self) -> Vec<Self::Item> {
        let mut out = Vec::with_capacity(self.size_hint().0);
        for item in self {
            out.push(item);
        }
        out
    }

    #[inline(always)]
    fn collect_string(self) -> String
    where
        Self: Iterator<Item = char>,
    {
        let mut out = String::with_capacity(self.size_hint().0);
        for item in self {
            out.push(item);
        }
        out
    }

    #[inline(always)]
    fn flatten_collect<B, I>(self) -> Vec<B>
    where
        Self: Iterator<Item = I>,
        I: IntoIterator<Item = B>,
    {
        let mut out = Vec::new();
        for item in self {
            for value in item {
                out.push(value);
            }
        }
        out
    }
}

impl<I: Iterator> IteratorExt for I {}
