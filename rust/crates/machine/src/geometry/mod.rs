//! Points, strokes, and where they lie on the sheet and on the machine.

mod orientation;
mod strokes;

pub use orientation::{Envelope, Orientation, OutOfBoundsError, SheetArea, jog_vector, travel_envelope};
pub(crate) use strokes::prepare;
pub use strokes::{Order, join_strokes, order_strokes, prepare_strokes, simplify, travel_length};
pub use vecscribe_geometry::{Point, Stroke, distance};
