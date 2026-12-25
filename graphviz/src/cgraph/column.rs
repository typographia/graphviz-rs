//! Reusable typed working columns for layout state (T-013).
//!
//! `Column<T>` owns a `Vec<T>` but takes and returns its allocation through a
//! small per-thread typed pool.  Layout state keeps the familiar `Vec<T>`
//! indexing and iterator API via `Deref`/`DerefMut`; assigning a new column
//! with `assign_vec` reuses the existing allocation when it is large enough.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, OnceLock};

const MAX_CACHED_BYTES: usize = 256 * 1024;
const MAX_CACHED_PER_TYPE: usize = 16;

type Pool = HashMap<TypeId, Vec<Box<dyn Any + Send>>>;

fn pool() -> &'static Mutex<Pool> {
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn take_vec<T: 'static + Send>() -> Vec<T> {
    let mut pool = pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(entries) = pool.get_mut(&TypeId::of::<T>()) else {
        return Vec::new();
    };
    while let Some(entry) = entries.pop() {
        if let Ok(mut vec) = entry.downcast::<Vec<T>>() {
            vec.clear();
            return *vec;
        }
    }
    Vec::new()
}

fn recycle_vec<T: 'static + Send>(mut vec: Vec<T>) {
    if vec.capacity() == 0 {
        return;
    }
    vec.clear();
    let bytes = std::mem::size_of::<T>().saturating_mul(vec.capacity());
    if bytes > MAX_CACHED_BYTES {
        return;
    }
    let mut pool = pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let entries = pool.entry(TypeId::of::<T>()).or_default();
    if entries.len() < MAX_CACHED_PER_TYPE {
        entries.push(Box::new(vec));
    }
}

/// Typed layout working column backed by a reusable pool allocation.
pub struct Column<T: 'static + Send> {
    data: Vec<T>,
}

impl<T: 'static + Send> Column<T> {
    pub fn new() -> Column<T> {
        Column {
            data: take_vec::<T>(),
        }
    }

    pub fn with_capacity(capacity: usize) -> Column<T> {
        let mut data = take_vec::<T>();
        data.clear();
        if data.capacity() < capacity {
            data.reserve(capacity - data.capacity());
        }
        Column { data }
    }

    pub fn filled(len: usize, value: T) -> Column<T>
    where
        T: Clone,
    {
        let mut column = Column::with_capacity(len);
        column.data.resize(len, value);
        column
    }

    fn ensure_pooled_capacity(&mut self, needed: usize) {
        if self.data.capacity() >= needed {
            return;
        }
        if self.data.is_empty() {
            let pooled = take_vec::<T>();
            if pooled.capacity() >= needed {
                self.data = pooled;
                return;
            }
            recycle_vec(pooled);
        }
        self.data.reserve(needed);
    }

    /// Replace the contents, reusing this column's allocation when it fits.
    pub fn assign_vec(&mut self, values: Vec<T>) {
        self.ensure_pooled_capacity(values.len());
        if values.len() <= self.data.capacity() {
            self.data.clear();
            self.data.extend(values);
        } else {
            let old = std::mem::replace(&mut self.data, values);
            recycle_vec(old);
        }
    }

    /// Replace the contents with `len` copies of `value`, reusing capacity.
    pub fn assign_filled(&mut self, len: usize, value: T)
    where
        T: Clone,
    {
        self.data.clear();
        self.ensure_pooled_capacity(len);
        self.data.resize(len, value);
    }

    /// Replace the contents from an iterator, reusing this allocation.
    pub fn assign_iter<I: IntoIterator<Item = T>>(&mut self, values: I) {
        self.data.clear();
        let iter = values.into_iter();
        let (lower, _) = iter.size_hint();
        self.ensure_pooled_capacity(lower);
        self.data.extend(iter);
    }

    pub fn into_vec(mut self) -> Vec<T> {
        std::mem::take(&mut self.data)
    }
}

impl<T: 'static + Send> Default for Column<T> {
    fn default() -> Column<T> {
        Column { data: Vec::new() }
    }
}

impl<T: 'static + Send + Clone> Clone for Column<T> {
    fn clone(&self) -> Column<T> {
        let mut column = Column::with_capacity(self.data.len());
        column.data.extend_from_slice(&self.data);
        column
    }
}

impl<T: 'static + Send + fmt::Debug> fmt::Debug for Column<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.data.fmt(f)
    }
}

impl<T: 'static + Send + PartialEq> PartialEq for Column<T> {
    fn eq(&self, other: &Column<T>) -> bool {
        self.data == other.data
    }
}

impl<T: 'static + Send> Eq for Column<T> where T: Eq {}

impl<T: 'static + Send> Drop for Column<T> {
    fn drop(&mut self) {
        let data = std::mem::take(&mut self.data);
        recycle_vec(data);
    }
}

impl<T: 'static + Send> Deref for Column<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        &self.data
    }
}

impl<T: 'static + Send> DerefMut for Column<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.data
    }
}

impl<T: 'static + Send> From<Vec<T>> for Column<T> {
    fn from(data: Vec<T>) -> Column<T> {
        Column { data }
    }
}

impl<T: 'static + Send> FromIterator<T> for Column<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Column<T> {
        let mut column = Column::new();
        column.data.extend(iter);
        column
    }
}

impl<T: 'static + Send> AsRef<[T]> for Column<T> {
    fn as_ref(&self) -> &[T] {
        &self.data
    }
}

impl<T: 'static + Send> IntoIterator for Column<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(mut self) -> Self::IntoIter {
        std::mem::take(&mut self.data).into_iter()
    }
}

impl<'a, T: 'static + Send> IntoIterator for &'a Column<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.data.iter()
    }
}

impl<'a, T: 'static + Send> IntoIterator for &'a mut Column<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.data.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assign_reuses_capacity_from_pool() {
        let mut first = Column::filled(64, 0u64);
        let ptr = first.as_ptr();
        first.assign_filled(32, 7u64);
        assert_eq!(first.len(), 32);
        assert_eq!(first.as_ptr(), ptr);
        drop(first);
        let second = Column::<u64>::with_capacity(32);
        assert!(second.capacity() >= 32);
    }
}
