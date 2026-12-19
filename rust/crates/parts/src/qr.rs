//! QR codes (ISO/IEC 18004, model 2) and the strokes a pen fills them with.

mod code;
mod correction;
mod error;
mod matrix;
mod strokes;

pub use code::{Code, Level, LevelChoice, MAX_TEXT, encode};
pub use error::QrError;
pub use strokes::{Drawn, LEAST_MODULE, MAX_SIDE, PEN, QUIET, QrText, RETRACE, Stroke, WIDTH, draw_qr, fill_modules};
