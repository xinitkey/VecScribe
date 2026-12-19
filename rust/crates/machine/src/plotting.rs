//! From the strokes of a sheet to a checked program, and back.

use std::fmt;

use crate::gcode::{InkStroke, ProgramReport, UnsafeProgramError, build_program, require_safe, trace_program};
use crate::geometry::{Order, Orientation, OutOfBoundsError, Stroke, prepare_strokes};
use crate::profile::MachineProfile;

/// A program that passed the safety check; there is no other way to get one.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    gcode: String,
    report: ProgramReport,
}

impl Program {
    /// The program itself.
    #[must_use]
    pub fn gcode(&self) -> &str {
        &self.gcode
    }

    /// What it does.
    #[must_use]
    pub fn report(&self) -> &ProgramReport {
        &self.report
    }

    fn checked(gcode: String, profile: &MachineProfile, orientation: &Orientation) -> Result<Self, PlotError> {
        let report = require_safe(&gcode, profile, orientation.reach())?;
        Ok(Self { gcode, report })
    }
}

/// There is no program for this drawing.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PlotError {
    /// It does not fit the sheet or the travel.
    OutOfBounds(OutOfBoundsError),
    /// The program did not pass the safety check.
    Unsafe(UnsafeProgramError),
}

impl fmt::Display for PlotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds(e) => e.fmt(f),
            Self::Unsafe(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PlotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::OutOfBounds(e) => Some(e),
            Self::Unsafe(e) => Some(e),
        }
    }
}

impl From<OutOfBoundsError> for PlotError {
    fn from(e: OutOfBoundsError) -> Self {
        Self::OutOfBounds(e)
    }
}

impl From<UnsafeProgramError> for PlotError {
    fn from(e: UnsafeProgramError) -> Self {
        Self::Unsafe(e)
    }
}

/// Writes the program of a sheet, then checks it: nothing that fails the check is ever given back.
///
/// # Errors
///
/// When the strokes do not fit, or the program is not safe.
pub fn make_program(
    strokes: &[Stroke],
    width: f64,
    height: f64,
    profile: &MachineProfile,
    order: Order,
) -> Result<Program, PlotError> {
    let orientation = Orientation::new(profile, width, height)?;
    let on_machine = orientation.strokes_to_machine(strokes)?;
    let ready = prepare_strokes(&on_machine, profile.motion.simplify, profile.motion.join, order);
    Program::checked(build_program(&ready, profile), profile, &orientation)
}

/// What a program will really draw, on the sheet.
///
/// # Errors
///
/// When the sheet has no size.
pub fn program_to_sheet(
    gcode: &str,
    width: f64,
    height: f64,
    profile: &MachineProfile,
) -> Result<Vec<InkStroke>, OutOfBoundsError> {
    let orientation = Orientation::new(profile, width, height)?;
    let mut ink = trace_program(gcode, profile, orientation.travel());
    for point in ink.iter_mut().flat_map(|s| &mut s.points) {
        *point = orientation.to_sheet(*point);
    }
    Ok(ink)
}

/// The program of strokes not drawn yet, with whatever pen, speeds and axes the profile has now.
///
/// They come from a program, so they are neither reordered nor simplified again.
///
/// # Errors
///
/// When the strokes do not fit, or the program is not safe.
pub fn rest_of_sheet(strokes: &[Stroke], width: f64, height: f64, profile: &MachineProfile) -> Result<Program, PlotError> {
    let orientation = Orientation::new(profile, width, height)?;
    let on_machine = orientation.strokes_to_machine(strokes)?;
    Program::checked(build_program(&on_machine, profile), profile, &orientation)
}
