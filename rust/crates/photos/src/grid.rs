//! Numbers per pixel of a picture, as numpy arrays of two dimensions.

/// Numbers per pixel, row by row.
pub(crate) struct Grid<T> {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) v: Vec<T>,
}

impl<T: Copy> Grid<T> {
    pub(crate) fn with(&self, v: Vec<T>) -> Self {
        Self { width: self.width, height: self.height, v }
    }

    /// `_extreme`: the largest or smallest of the `n` × `n` around (`n` odd), the edges going on.
    pub(crate) fn extreme(&self, n: usize, pick: impl Fn(T, T) -> T + Copy) -> Self {
        self.with(vecscribe_imaging::extreme_around(&self.v, self.width, n, pick))
    }
}

impl<T> Grid<T> {
    pub(crate) fn with_values<U>(&self, v: Vec<U>) -> Grid<U> {
        Grid { width: self.width, height: self.height, v }
    }
}
