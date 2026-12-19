//! Coordinates of the sheet and of the machine.
//!
//! Layout works on the sheet: origin at its top left corner, x to the right, y down, millimetres. The zero of the machine
//! is the corner where the carriage is parked, and its axes may run either way along either edge. The calibration records
//! where the pen went on X+ and Y+, so mapping a point is two dot products, whatever the wiring is.

use std::fmt;

use super::{Point, Stroke};
use crate::numbers::{general, greater, lesser};
use crate::profile::{Axes, Corner, Direction, MachineProfile};

/// How far a point may be off the reachable part before the drawing is refused; nearer ones are put onto its edge, mm.
const ROUNDING: f64 = 0.05;
/// How far a coordinate may be outside an envelope, for the rounding of a program, mm.
const TOLERANCE: f64 = 0.02;

/// The drawing does not fit the sheet or the travel of the machine.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum OutOfBoundsError {
    /// A sheet without a size.
    NoSheet,
    /// A coordinate that is not a finite number.
    NotANumber,
    /// The drawing runs so many millimetres out of the part of the sheet the pen gets to.
    OutOfReach {
        /// How far, mm.
        by: f64,
        /// Width of the sheet, mm.
        width: f64,
        /// Height of the sheet, mm.
        height: f64,
        /// What the pen gets to.
        reach: SheetArea,
    },
}

impl fmt::Display for OutOfBoundsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSheet => write!(f, "sheet size must be positive"),
            Self::NotANumber => write!(f, "the drawing has a point that is not a number"),
            Self::OutOfReach { by, width, height, reach } => write!(
                f,
                "the drawing runs {by:.1} mm out of reach: on the {}x{} mm sheet the pen gets to x {}..{}, y {}..{} mm",
                general(*width),
                general(*height),
                general(reach.left),
                general(reach.right),
                general(reach.top),
                general(reach.bottom)
            ),
        }
    }
}

impl std::error::Error for OutOfBoundsError {}

/// A box of allowed coordinates of the machine, mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Envelope {
    /// Least X.
    pub x_min: f64,
    /// Greatest X.
    pub x_max: f64,
    /// Least Y.
    pub y_min: f64,
    /// Greatest Y.
    pub y_max: f64,
}

impl Envelope {
    /// Whether a point may be gone to; a rounding error outside still counts as inside.
    #[must_use]
    pub fn contains(&self, p: Point) -> bool {
        (self.x_min - TOLERANCE..=self.x_max + TOLERANCE).contains(&p.x)
            && (self.y_min - TOLERANCE..=self.y_max + TOLERANCE).contains(&p.y)
    }

    /// What lies in both.
    #[must_use]
    pub fn intersect(&self, other: &Self) -> Self {
        Self {
            x_min: greater(self.x_min, other.x_min),
            x_max: lesser(self.x_max, other.x_max),
            y_min: greater(self.y_min, other.y_min),
            y_max: lesser(self.y_max, other.y_max),
        }
    }
}

impl fmt::Display for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { x_min, x_max, y_min, y_max } = *self;
        write!(f, "X {}..{}, Y {}..{} mm", general(x_min), general(x_max), general(y_min), general(y_max))
    }
}

/// A part of the sheet, mm from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetArea {
    /// Its left edge.
    pub left: f64,
    /// Its upper edge.
    pub top: f64,
    /// Its right edge.
    pub right: f64,
    /// Its lower edge.
    pub bottom: f64,
}

fn corner_point(corner: Corner, width: f64, height: f64) -> Point {
    Point::new(if corner.is_right() { width } else { 0.0 }, if corner.is_bottom() { height } else { 0.0 })
}

/// Coordinates of the machine that can be reached from the corner it is parked at.
#[must_use]
pub fn travel_envelope(axes: &Axes, travel_x: f64, travel_y: f64) -> Envelope {
    let inward = [
        if axes.corner.is_right() { Direction::Left } else { Direction::Right },
        if axes.corner.is_bottom() { Direction::Up } else { Direction::Down },
    ];
    let span = |direction, travel: f64| if inward.contains(&direction) { (0.0, travel) } else { (-travel, 0.0) };
    let ((x_min, x_max), (y_min, y_max)) = (span(axes.x_dir, travel_x), span(axes.y_dir, travel_y));
    Envelope { x_min, x_max, y_min, y_max }
}

/// Maps one size of sheet onto one machine.
///
/// The sheet may be larger than the travel, like a notebook on a small plotter: `reach` is what the pen can get to.
#[derive(Debug, Clone, PartialEq)]
pub struct Orientation {
    width: f64,
    height: f64,
    corner: Point,
    x_dir: Point,
    y_dir: Point,
    travel: Envelope,
    reach: Envelope,
    reach_on_sheet: SheetArea,
}

impl Orientation {
    /// # Errors
    ///
    /// When the sheet has no size.
    pub fn new(profile: &MachineProfile, width: f64, height: f64) -> Result<Self, OutOfBoundsError> {
        if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
            return Err(OutOfBoundsError::NoSheet);
        }
        let axes = &profile.axes;
        let travel = travel_envelope(axes, profile.travel_x, profile.travel_y);
        let nothing = SheetArea { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
        let mut out = Self {
            width,
            height,
            corner: corner_point(axes.corner, width, height),
            x_dir: axes.x_dir.vector(),
            y_dir: axes.y_dir.vector(),
            travel,
            reach: travel,
            reach_on_sheet: nothing,
        };
        out.reach = travel.intersect(&out.sheet());
        let a = out.to_sheet(Point::new(out.reach.x_min, out.reach.y_min));
        let b = out.to_sheet(Point::new(out.reach.x_max, out.reach.y_max));
        out.reach_on_sheet =
            SheetArea { left: lesser(a.x, b.x), top: lesser(a.y, b.y), right: greater(a.x, b.x), bottom: greater(a.y, b.y) };
        Ok(out)
    }

    /// What the machine can reach, wherever the sheet is.
    #[must_use]
    pub fn travel(&self) -> Envelope {
        self.travel
    }

    /// What the pen can get to on this sheet, in coordinates of the machine.
    #[must_use]
    pub fn reach(&self) -> Envelope {
        self.reach
    }

    /// What the pen can get to, on the sheet.
    #[must_use]
    pub fn reach_on_sheet(&self) -> SheetArea {
        self.reach_on_sheet
    }

    /// The whole sheet, in coordinates of the machine.
    #[must_use]
    pub fn sheet(&self) -> Envelope {
        let corners = [(0.0, 0.0), (0.0, self.height), (self.width, 0.0), (self.width, self.height)];
        let mut on_machine = corners.map(|c| self.to_machine(c.into())).into_iter();
        let first = on_machine.next().unwrap_or_default();
        let start = Envelope { x_min: first.x, x_max: first.x, y_min: first.y, y_max: first.y };
        on_machine.fold(start, |e, p| Envelope {
            x_min: lesser(e.x_min, p.x),
            x_max: greater(e.x_max, p.x),
            y_min: lesser(e.y_min, p.y),
            y_max: greater(e.y_max, p.y),
        })
    }

    /// From the sheet to the machine.
    #[must_use]
    pub fn to_machine(&self, p: Point) -> Point {
        let (dx, dy) = (p.x - self.corner.x, p.y - self.corner.y);
        Point::new(dx * self.x_dir.x + dy * self.x_dir.y, dx * self.y_dir.x + dy * self.y_dir.y)
    }

    /// From the machine to the sheet.
    #[must_use]
    pub fn to_sheet(&self, p: Point) -> Point {
        Point::new(
            self.corner.x + p.x * self.x_dir.x + p.y * self.y_dir.x,
            self.corner.y + p.x * self.x_dir.y + p.y * self.y_dir.y,
        )
    }

    /// Maps the strokes of a sheet.
    ///
    /// Points within a rounding error of the edge are put onto it. Farther ones are refused instead of being clamped,
    /// because that would silently distort the drawing.
    ///
    /// # Errors
    ///
    /// For anything the pen cannot or must not reach.
    pub fn strokes_to_machine(&self, strokes: &[Stroke]) -> Result<Vec<Stroke>, OutOfBoundsError> {
        let area = self.reach_on_sheet;
        let mut worst = 0.0_f64;
        let mut out = Vec::with_capacity(strokes.len());
        for stroke in strokes {
            let mut mapped = Vec::with_capacity(stroke.len());
            for &p in stroke {
                if !(p.x.is_finite() && p.y.is_finite()) {
                    return Err(OutOfBoundsError::NotANumber);
                }
                let inside = Point::new(lesser(greater(p.x, area.left), area.right), lesser(greater(p.y, area.top), area.bottom));
                worst = worst.max((p.x - inside.x).abs()).max((p.y - inside.y).abs());
                mapped.push(self.to_machine(inside));
            }
            out.push(mapped);
        }
        if worst > ROUNDING {
            return Err(OutOfBoundsError::OutOfReach { by: worst, width: self.width, height: self.height, reach: area });
        }
        Ok(out)
    }
}

/// The move of the machine that takes the pen so far in a direction as seen on the sheet.
#[must_use]
pub fn jog_vector(axes: &Axes, direction: Direction, distance: f64) -> Point {
    let (p, x, y) = (direction.vector(), axes.x_dir.vector(), axes.y_dir.vector());
    Point::new((p.x * x.x + p.y * x.y) * distance, (p.x * y.x + p.y * y.y) * distance)
}
