//! From the strokes of a sheet to a checked program, and back.

use std::fmt;

use crate::gcode::{
    InkStroke, PenGroup, ProgramReport, UnsafeProgramError, build_program_with_pens, pen_stops, require_safe, trace_program,
};
use crate::geometry::{Order, Orientation, OutOfBoundsError, Stroke, prepare};
use crate::pens::{SheetPens, USUAL_PEN};
use crate::profile::MachineProfile;

/// A program that passed the safety check; there is no other way to get one.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    gcode: String,
    report: ProgramReport,
    /// From which line on which pen is in the holder; the first from line 0.
    turns: Vec<(usize, u8)>,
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

    /// The pen in the holder at a line, from one.
    #[must_use]
    pub fn pen_at(&self, line: usize) -> u8 {
        let turn = self.turns.iter().rev().find(|turn| turn.0 <= line);
        turn.map_or(USUAL_PEN, |turn| turn.1)
    }

    fn checked(groups: &[PenGroup<'_>], profile: &MachineProfile, orientation: &Orientation) -> Result<Self, PlotError> {
        let gcode = build_program_with_pens(groups, profile);
        let report = require_safe(&gcode, profile, orientation.reach())?;
        let first = (0, groups.first().map_or(USUAL_PEN, |group| group.pen));
        let turns = std::iter::once(first).chain(pen_stops(&gcode).iter().map(|stop| (stop.line, stop.pen))).collect();
        Ok(Self { gcode, report, turns })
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
    make_program_with_pens(strokes, &SheetPens::default(), None, width, height, profile, order)
}

/// [`make_program`] for a sheet written with several pens: all strokes of a pen, in the order a sheet of only them would
/// have, then a stop, then those of the next. It begins with the pen in the holder if the sheet needs that one, and
/// with a stop if it does not; without a pen in the holder, with whatever pen the sheet needs first. For one pen that is
/// there it is the program [`make_program`] gives.
///
/// # Errors
///
/// As [`make_program`].
pub fn make_program_with_pens(
    strokes: &[Stroke],
    pens: &SheetPens,
    in_holder: Option<u8>,
    width: f64,
    height: f64,
    profile: &MachineProfile,
    order: Order,
) -> Result<Program, PlotError> {
    let orientation = Orientation::new(profile, width, height)?;
    let mut on_machine: Vec<(u8, Stroke)> =
        orientation.strokes_to_machine(strokes)?.into_iter().enumerate().map(|(n, stroke)| (pens.of(n), stroke)).collect();
    let mut ready = Vec::new();
    for pen in pens.order(strokes, in_holder) {
        let mine = on_machine.iter_mut().filter(|(of, _)| *of == pen).map(|(_, stroke)| std::mem::take(stroke)).collect();
        ready.push((pen, prepare(mine, profile.motion.simplify, profile.motion.join, order)));
    }
    let groups = ready.iter().map(|(pen, strokes)| PenGroup { pen: *pen, name: pens.name(*pen), strokes }).collect();
    Program::checked(&asking_first(groups, in_holder), profile, &orientation)
}

/// Before the first stroke stands a stop when another pen is in the holder.
fn asking_first(mut groups: Vec<PenGroup<'_>>, in_holder: Option<u8>) -> Vec<PenGroup<'_>> {
    if let (Some(pen), Some(first)) = (in_holder, groups.first())
        && pen != first.pen
    {
        groups.insert(0, PenGroup { pen, name: "", strokes: &[] });
    }
    groups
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
    rest_of_sheet_with_pens(strokes, &SheetPens::default(), None, width, height, profile)
}

/// [`rest_of_sheet`] for a sheet written with several pens: it stops wherever the next stroke needs another one, also
/// before the first if that is not the one in the holder.
///
/// # Errors
///
/// As [`rest_of_sheet`].
pub fn rest_of_sheet_with_pens(
    strokes: &[Stroke],
    pens: &SheetPens,
    in_holder: Option<u8>,
    width: f64,
    height: f64,
    profile: &MachineProfile,
) -> Result<Program, PlotError> {
    let orientation = Orientation::new(profile, width, height)?;
    let on_machine = orientation.strokes_to_machine(strokes)?;
    let mut groups: Vec<PenGroup<'_>> = Vec::new();
    let mut left = &on_machine[..];
    while !left.is_empty() {
        let first = on_machine.len() - left.len();
        let pen = pens.of(first);
        let count = (first..on_machine.len()).take_while(|&n| pens.of(n) == pen).count();
        let (mine, later) = left.split_at(count);
        groups.push(PenGroup { pen, name: pens.name(pen), strokes: mine });
        left = later;
    }
    Program::checked(&asking_first(groups, in_holder), profile, &orientation)
}
