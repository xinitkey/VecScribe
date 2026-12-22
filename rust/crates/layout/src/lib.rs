//! Where everything goes on a sheet, and how a hand writes it.

mod alive;
mod face;
mod formula;
pub mod hand;
mod notebook;
mod pens;
mod python;
mod settings;
mod sheets;
mod table;

pub use notebook::{
    DrawPicture, Element, ElementKind, LayoutError, MAX_PAGES, Mark, NotePage, NoteResult, PictureStrokes, Problem, WrittenWord,
    is_fenced, layout_note,
};
pub use pens::{Part, PenLook, Pens};
pub use settings::SheetError;
pub use sheets::{HandStyle, HandStyleData, Reach, SheetSpec, SheetSpecData};
