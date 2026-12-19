//! Points, strokes and their distance; and work shared by the processors, which every crate above does with them.

mod parallel;
mod point;
pub mod python;

pub use parallel::in_parallel;
pub use point::{Point, Stroke, distance};
