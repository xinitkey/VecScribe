//! Programs for a Grbl pen plotter, and the check that nothing dangerous is in them.

mod check;
mod pen;
mod program;

pub use check::{
    Bounds, Fault, InkStroke, ProgramReport, UnsafeProgramError, Violation, check_program, clean_lines, pen_up_lines,
    require_safe, trace_program,
};
pub use pen::{PenState, pen_move, safe_finish};
pub use program::build_program;
