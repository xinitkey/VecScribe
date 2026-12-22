//! Programs for a Grbl pen plotter, and the check that nothing dangerous is in them.

mod check;
mod pen;
mod program;
mod stop;

pub use check::{
    Bounds, Fault, InkStroke, ProgramReport, UnsafeProgramError, Violation, check_program, clean_lines, pen_up_lines,
    require_safe, trace_program,
};
pub use pen::{PenState, pen_move, safe_finish};
pub use program::{PenGroup, build_program, build_program_with_pens};
pub use stop::{PenStop, pen_stops, until_stop};
