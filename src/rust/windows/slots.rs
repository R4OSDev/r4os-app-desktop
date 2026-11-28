//! Window-indexed storage. The first four records preserve the original
//! placement templates. Admission grows side tables before exposing a slot.
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

pub const INITIAL: usize = 4;
pub struct Slots<T>(Vec<T>);
impl<T: Default> Default for Slots<T> {
    fn default() -> Self { Self::from_fn(INITIAL, |_| T::default()) }
}
impl<T> Slots<T> {
    pub fn from_fn(len: usize, mut make: impl FnMut(usize) -> T) -> Self {
        Self((0..len).map(&mut make).collect())
    }
    /// Reserve backing storage without publishing a window index.
    pub fn reserve(&mut self, len: usize) -> bool {
        len <= self.0.len() || self.0.try_reserve(len - self.0.len()).is_ok()
    }
    pub fn ensure_with(&mut self, len: usize, mut make: impl FnMut(usize) -> T) -> bool {
        if len <= self.0.len() { return true; }
        if !self.reserve(len) { return false; }
        for i in self.0.len()..len { self.0.push(make(i)); }
        true
    }
}
impl<T: Default> Slots<T> {
    pub fn ensure(&mut self, len: usize) -> bool { self.ensure_with(len, |_| T::default()) }
}
impl<T> Deref for Slots<T> { type Target = [T]; fn deref(&self) -> &[T] { &self.0 } }
impl<T> DerefMut for Slots<T> { fn deref_mut(&mut self) -> &mut [T] { &mut self.0 } }

/// The usual change touches one or two nearby windows without allocating.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct WindowBits { first: u64, more: Vec<u64> }
impl WindowBits {
    pub fn one(index: usize) -> Self { let mut s = Self::default(); s.insert(index); s }
    pub fn contains(&self, i: usize) -> bool {
        let bits = if i < 64 { self.first } else { self.more.get(i / 64 - 1).copied().unwrap_or(0) };
        bits & (1u64 << (i % 64)) != 0
    }
    pub fn insert(&mut self, i: usize) {
        if i < 64 { self.first |= 1u64 << i; } else {
            let word = i / 64 - 1;
            if self.more.len() <= word { self.more.resize(word + 1, 0); }
            self.more[word] |= 1u64 << (i % 64);
        }
    }
    pub fn any(&self) -> bool { self.first != 0 || self.more.iter().any(|&bits| bits != 0) }
}

impl<'a, T> IntoIterator for &'a Slots<T> {
    type Item = &'a T; type IntoIter = core::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter { self.iter() }
}
impl<'a, T> IntoIterator for &'a mut Slots<T> {
    type Item = &'a mut T; type IntoIter = core::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter { self.iter_mut() }
}
