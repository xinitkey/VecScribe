//! From strokes on a sheet to a checked program for the plotter.
//!
//! Nothing here talks to a plotter or draws on a screen. [`plotting::make_program`] is the way in: it maps the strokes
//! onto the machine, writes the program and gives it back only after the safety check let it pass.

pub mod gcode;
pub mod geometry;
pub mod numbers;
pub mod pens;
pub mod plotting;
pub mod profile;
