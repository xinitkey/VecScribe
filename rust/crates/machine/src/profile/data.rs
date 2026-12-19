//! The values of a profile and what is asked of them.

use std::ops::Deref;

use super::ProfileError;
use crate::geometry::Point;
use crate::numbers::general;

/// How the pen is lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PenMechanism {
    /// By the Z axis: `G1 Z<mm>`.
    #[default]
    Z,
    /// By the spindle output: `M3 S<value>`.
    Spindle,
}

/// Where the pen goes as seen on the sheet, its top edge up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// To the right.
    Right,
    /// To the left.
    Left,
    /// Towards the top edge.
    Up,
    /// Towards the bottom edge.
    Down,
}

impl Direction {
    /// Unit vector on the sheet, x to the right, y down.
    #[must_use]
    pub const fn vector(self) -> Point {
        match self {
            Self::Right => Point::new(1.0, 0.0),
            Self::Left => Point::new(-1.0, 0.0),
            Self::Up => Point::new(0.0, -1.0),
            Self::Down => Point::new(0.0, 1.0),
        }
    }

    /// Whether it runs along the upper edge of the sheet.
    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }
}

/// The corner of the sheet the carriage is parked at: the zero of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Corner {
    /// Top left.
    #[default]
    TopLeft,
    /// Top right.
    TopRight,
    /// Bottom left.
    BottomLeft,
    /// Bottom right.
    BottomRight,
}

impl Corner {
    /// Whether it lies on the right edge.
    #[must_use]
    pub const fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }

    /// Whether it lies on the bottom edge.
    #[must_use]
    pub const fn is_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }
}

/// The pen: how it is lifted, how far, and how long that takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    /// How the pen is lifted.
    pub mechanism: PenMechanism,
    /// Z with the pen up, mm.
    pub z_up: f64,
    /// Z with the pen down, mm.
    pub z_down: f64,
    /// The speed the pen was tested at, mm/min.
    pub z_feed: f64,
    /// Z never goes farther than this to either side, mm.
    pub z_limit: f64,
    /// S with the pen up.
    pub s_up: i64,
    /// S with the pen down.
    pub s_down: i64,
    /// The largest S, `$30`.
    pub s_max: i64,
    /// Seconds to wait after the pen was lifted.
    pub delay_up: f64,
    /// Seconds to wait after the pen was lowered.
    pub delay_down: f64,
    /// Whether a person has tried these values.
    pub calibrated: bool,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            mechanism: PenMechanism::Z,
            z_up: 0.0,
            z_down: 2.0,
            z_feed: 500.0,
            z_limit: 10.0,
            s_up: 0,
            s_down: 25,
            s_max: 25,
            delay_up: 0.2,
            delay_down: 0.2,
            calibrated: false,
        }
    }
}

/// How the axes lie on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Axes {
    /// Where the carriage is parked.
    pub corner: Corner,
    /// Where the pen goes on X+ of the machine.
    pub x_dir: Direction,
    /// Where the pen goes on Y+ of the machine.
    pub y_dir: Direction,
    /// Whether a person has tried these values.
    pub calibrated: bool,
}

impl Default for Axes {
    fn default() -> Self {
        Self { corner: Corner::TopLeft, x_dir: Direction::Right, y_dir: Direction::Down, calibrated: false }
    }
}

/// Speeds, and how strokes are cleaned up.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    /// Speed with the pen down, mm/min.
    pub draw_feed: f64,
    /// Speed with the pen up, mm/min.
    pub travel_feed: f64,
    /// The speed of `G0`, `$110` and `$111`, mm/min.
    pub max_feed: f64,
    /// Acceleration, mm/s², only for telling how long a sheet takes.
    pub max_accel: f64,
    /// Points nearer to the line are left out, mm.
    pub simplify: f64,
    /// Strokes whose ends are nearer are joined, mm.
    pub join: f64,
}

impl Default for Motion {
    fn default() -> Self {
        Self { draw_feed: 2000.0, travel_feed: 4000.0, max_feed: 5000.0, max_accel: 3000.0, simplify: 0.04, join: 0.12 }
    }
}

/// The connection to the plotter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// `COM3`, `/dev/cu.usbserial-*`, `socket://host:7000`.
    pub port: String,
    /// Bits per second.
    pub baudrate: i64,
    /// Unacknowledged bytes allowed in flight.
    pub rx_budget: i64,
}

impl Default for Link {
    fn default() -> Self {
        Self { port: String::new(), baudrate: 115_200, rx_budget: 100 }
    }
}

/// The values of a profile, not looked at yet; [`MachineProfile`] is what the rest of the program takes.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileData {
    /// What the user calls the machine.
    pub name: String,
    /// How far the carriage goes along X, mm.
    pub travel_x: f64,
    /// How far the carriage goes along Y, mm.
    pub travel_y: f64,
    /// The pen.
    pub pen: Pen,
    /// The axes.
    pub axes: Axes,
    /// Speeds.
    pub motion: Motion,
    /// The connection.
    pub link: Link,
    /// G54 as it was found on the first connect, so that it can be put back for other software.
    pub original_g54: Option<Vec<f64>>,
    /// `$1` as it was found on the first connect.
    pub original_idle_delay: Option<i64>,
    /// `$1=255` while connected, the original otherwise.
    pub hold_motors: bool,
    /// Whether the carriage goes to zero after a sheet; else the raised pen stays where it ended.
    pub go_home: bool,
}

impl Default for ProfileData {
    fn default() -> Self {
        Self {
            name: "Pen plotter".to_owned(),
            travel_x: 300.0,
            travel_y: 300.0,
            pen: Pen::default(),
            axes: Axes::default(),
            motion: Motion::default(),
            link: Link::default(),
            original_g54: None,
            original_idle_delay: None,
            hold_motors: false,
            go_home: true,
        }
    }
}

/// A profile whose values were looked at and belong together; it cannot be changed, only replaced.
///
/// The default is safe for an unknown Grbl pen plotter. Calibration fills in the rest.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MachineProfile(ProfileData);

impl MachineProfile {
    /// # Errors
    ///
    /// For a value out of its range, and for values that contradict each other.
    pub fn new(data: ProfileData) -> Result<Self, ProfileError> {
        data.pen.check()?;
        data.axes.check()?;
        data.motion.check()?;
        data.link.check()?;
        for (name, travel) in [("travel_x", data.travel_x), ("travel_y", data.travel_y)] {
            finite(name, travel)?;
            require(0.0 < travel && travel <= 2000.0, || format!("{name} must be within 1..2000 mm"))?;
        }
        for &offset in data.original_g54.iter().flatten() {
            finite("original_g54", offset)?;
        }
        Ok(Self(data))
    }

    /// The values, for making another profile of them.
    #[must_use]
    pub fn into_data(self) -> ProfileData {
        self.0
    }
}

impl Deref for MachineProfile {
    type Target = ProfileData;

    fn deref(&self) -> &ProfileData {
        &self.0
    }
}

fn require(ok: bool, message: impl FnOnce() -> String) -> Result<(), ProfileError> {
    if ok { Ok(()) } else { Err(ProfileError::new(message())) }
}

fn finite(name: &str, value: f64) -> Result<(), ProfileError> {
    require(value.is_finite(), || format!("{name} must be a finite number"))
}

impl Pen {
    fn check(&self) -> Result<(), ProfileError> {
        for (name, value) in [
            ("z_up", self.z_up),
            ("z_down", self.z_down),
            ("z_feed", self.z_feed),
            ("z_limit", self.z_limit),
            ("delay_up", self.delay_up),
            ("delay_down", self.delay_down),
        ] {
            finite(name, value)?;
        }
        require(0.0 < self.z_limit && self.z_limit <= 50.0, || "z_limit must be within 0..50 mm".to_owned())?;
        for (name, z) in [("z_up", self.z_up), ("z_down", self.z_down)] {
            require(z.abs() <= self.z_limit, || format!("{name} must be within +-{} mm", general(self.z_limit)))?;
        }
        require(0.0 < self.z_feed && self.z_feed <= 8000.0, || "z_feed must be within 1..8000 mm/min".to_owned())?;
        require(0 < self.s_max && self.s_max <= 1000, || "s_max must be within 1..1000".to_owned())?;
        for (name, s) in [("s_up", self.s_up), ("s_down", self.s_down)] {
            require((0..=self.s_max).contains(&s), || format!("{name} must be within 0..{}", self.s_max))?;
        }
        for (name, delay) in [("delay_up", self.delay_up), ("delay_down", self.delay_down)] {
            require((0.0..=5.0).contains(&delay), || format!("{name} must be within 0..5 s"))?;
        }
        let differ = match self.mechanism {
            PenMechanism::Z => self.z_up != self.z_down,
            PenMechanism::Spindle => self.s_up != self.s_down,
        };
        require(differ, || "pen-up and pen-down positions must differ".to_owned())
    }
}

impl Axes {
    fn check(&self) -> Result<(), ProfileError> {
        require(self.x_dir.is_horizontal() != self.y_dir.is_horizontal(), || {
            "X+ and Y+ must move along different sheet edges".to_owned()
        })
    }
}

impl Motion {
    fn check(&self) -> Result<(), ProfileError> {
        for (name, value) in [
            ("draw_feed", self.draw_feed),
            ("travel_feed", self.travel_feed),
            ("max_feed", self.max_feed),
            ("max_accel", self.max_accel),
            ("simplify", self.simplify),
            ("join", self.join),
        ] {
            finite(name, value)?;
        }
        require(0.0 < self.max_feed && self.max_feed <= 20_000.0, || "max_feed must be within 1..20000 mm/min".to_owned())?;
        require(0.0 < self.max_accel, || "max_accel must be positive".to_owned())?;
        for (name, feed) in [("draw_feed", self.draw_feed), ("travel_feed", self.travel_feed)] {
            require(0.0 < feed && feed <= self.max_feed, || {
                format!("{name} must be within 1..{} mm/min", general(self.max_feed))
            })?;
        }
        for (name, value) in [("simplify", self.simplify), ("join", self.join)] {
            require((0.0..=1.0).contains(&value), || format!("{name} must be within 0..1 mm"))?;
        }
        Ok(())
    }
}

impl Link {
    fn check(&self) -> Result<(), ProfileError> {
        require(self.baudrate > 0, || "baudrate must be positive".to_owned())?;
        require((32..=65_536).contains(&self.rx_budget), || "rx_budget must be within 32..65536".to_owned())
    }
}
