//! Profiles as JSON, the way `profile.json` and the pages have them.

use std::fmt;

use serde_json::{Map, Value, json};

use super::data::{Axes, Corner, Direction, Link, MachineProfile, Motion, Pen, PenMechanism, ProfileData};

/// The data of a profile is inconsistent or out of range.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct ProfileError(String);

impl ProfileError {
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// The name of the refusal, the same as in the Python version.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "ProfileError"
    }
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProfileError {}

type Object = Map<String, Value>;

/// The names of an enum in JSON.
trait Named: Sized + Copy + PartialEq + 'static {
    const NAMES: &'static [(&'static str, Self)];

    fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(_, v)| *v == self).map_or("", |(n, _)| n)
    }
}

impl Named for PenMechanism {
    const NAMES: &'static [(&'static str, Self)] = &[("z", Self::Z), ("spindle", Self::Spindle)];
}

impl Named for Direction {
    const NAMES: &'static [(&'static str, Self)] =
        &[("right", Self::Right), ("left", Self::Left), ("up", Self::Up), ("down", Self::Down)];
}

impl Named for Corner {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("top-left", Self::TopLeft),
        ("top-right", Self::TopRight),
        ("bottom-left", Self::BottomLeft),
        ("bottom-right", Self::BottomRight),
    ];
}

/// The fields of an object, each taken at most once; what is left over is not known here.
struct Fields(Object);

impl Fields {
    fn of(owner: &str, value: Value) -> Result<Self, ProfileError> {
        match value {
            Value::Object(fields) => Ok(Self(fields)),
            _ => Err(ProfileError::new(format!("{owner}: expected an object"))),
        }
    }

    fn take<T>(&mut self, name: &str, into: &mut T, read: impl FnOnce(&Value) -> Option<T>) -> Result<(), ProfileError> {
        if let Some(value) = self.0.shift_remove(name) {
            *into = read(&value).ok_or_else(|| ProfileError::new(format!("bad value for {name}: {value}")))?;
        }
        Ok(())
    }

    fn number(&mut self, name: &str, into: &mut f64) -> Result<(), ProfileError> {
        self.take(name, into, read_number)
    }

    fn integer(&mut self, name: &str, into: &mut i64) -> Result<(), ProfileError> {
        self.take(name, into, read_integer)
    }

    fn flag(&mut self, name: &str, into: &mut bool) -> Result<(), ProfileError> {
        self.take(name, into, Value::as_bool)
    }

    fn text(&mut self, name: &str, into: &mut String) -> Result<(), ProfileError> {
        self.take(name, into, |v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
    }

    fn choice<T: Named>(&mut self, name: &str, into: &mut T) -> Result<(), ProfileError> {
        self.take(name, into, |v| T::NAMES.iter().find(|(n, _)| Some(*n) == v.as_str()).map(|(_, v)| *v))
    }

    fn part<T>(
        &mut self,
        name: &str,
        into: &mut T,
        read: impl FnOnce(Self, &mut T) -> Result<(), ProfileError>,
    ) -> Result<(), ProfileError> {
        match self.0.shift_remove(name) {
            Some(value) => read(Self::of(name, value)?, into),
            None => Ok(()),
        }
    }

    fn end(self) -> Result<(), ProfileError> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut unknown: Vec<&str> = self.0.keys().map(String::as_str).collect();
        unknown.sort_unstable();
        Err(ProfileError::new(format!("unknown profile fields: {}", unknown.join(", "))))
    }
}

fn read_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A number with a fraction is cut off, as the Python version does.
fn read_integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|v| v.trunc() as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Null is none.
fn read_optional<T>(value: &Value, read: impl FnOnce(&Value) -> Option<T>) -> Option<Option<T>> {
    if value.is_null() { Some(None) } else { read(value).map(Some) }
}

fn read_pen(mut f: Fields, pen: &mut Pen) -> Result<(), ProfileError> {
    f.choice("mechanism", &mut pen.mechanism)?;
    f.number("z_up", &mut pen.z_up)?;
    f.number("z_down", &mut pen.z_down)?;
    f.number("z_feed", &mut pen.z_feed)?;
    f.number("z_limit", &mut pen.z_limit)?;
    f.integer("s_up", &mut pen.s_up)?;
    f.integer("s_down", &mut pen.s_down)?;
    f.integer("s_max", &mut pen.s_max)?;
    f.number("delay_up", &mut pen.delay_up)?;
    f.number("delay_down", &mut pen.delay_down)?;
    f.flag("calibrated", &mut pen.calibrated)?;
    f.end()
}

fn read_axes(mut f: Fields, axes: &mut Axes) -> Result<(), ProfileError> {
    f.choice("corner", &mut axes.corner)?;
    f.choice("x_dir", &mut axes.x_dir)?;
    f.choice("y_dir", &mut axes.y_dir)?;
    f.flag("calibrated", &mut axes.calibrated)?;
    f.end()
}

fn read_motion(mut f: Fields, motion: &mut Motion) -> Result<(), ProfileError> {
    f.number("draw_feed", &mut motion.draw_feed)?;
    f.number("travel_feed", &mut motion.travel_feed)?;
    f.number("max_feed", &mut motion.max_feed)?;
    f.number("max_accel", &mut motion.max_accel)?;
    f.number("simplify", &mut motion.simplify)?;
    f.number("join", &mut motion.join)?;
    f.end()
}

fn read_link(mut f: Fields, link: &mut Link) -> Result<(), ProfileError> {
    f.text("port", &mut link.port)?;
    f.integer("baudrate", &mut link.baudrate)?;
    f.integer("rx_budget", &mut link.rx_budget)?;
    f.end()
}

impl MachineProfile {
    /// Reads a profile; what is left out has its default.
    ///
    /// # Errors
    ///
    /// For unknown fields, and for values that are wrong or contradict each other.
    pub fn from_json(value: Value) -> Result<Self, ProfileError> {
        let mut f = Fields::of("MachineProfile", value)?;
        let mut data = ProfileData::default();
        f.text("name", &mut data.name)?;
        f.number("travel_x", &mut data.travel_x)?;
        f.number("travel_y", &mut data.travel_y)?;
        f.part("pen", &mut data.pen, read_pen)?;
        f.part("axes", &mut data.axes, read_axes)?;
        f.part("motion", &mut data.motion, read_motion)?;
        f.part("link", &mut data.link, read_link)?;
        f.take("original_g54", &mut data.original_g54, |v| {
            read_optional(v, |v| v.as_array()?.iter().map(Value::as_f64).collect())
        })?;
        f.take("original_idle_delay", &mut data.original_idle_delay, |v| read_optional(v, Value::as_i64))?;
        f.flag("hold_motors", &mut data.hold_motors)?;
        f.flag("go_home", &mut data.go_home)?;
        f.end()?;
        Self::new(data)
    }

    /// All values, in the order they are written to the file.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let ProfileData { name, travel_x, travel_y, pen, axes, motion, link, .. } = &**self;
        json!({
            "name": name,
            "travel_x": travel_x,
            "travel_y": travel_y,
            "pen": {
                "mechanism": pen.mechanism.name(),
                "z_up": pen.z_up,
                "z_down": pen.z_down,
                "z_feed": pen.z_feed,
                "z_limit": pen.z_limit,
                "s_up": pen.s_up,
                "s_down": pen.s_down,
                "s_max": pen.s_max,
                "delay_up": pen.delay_up,
                "delay_down": pen.delay_down,
                "calibrated": pen.calibrated,
            },
            "axes": {
                "corner": axes.corner.name(),
                "x_dir": axes.x_dir.name(),
                "y_dir": axes.y_dir.name(),
                "calibrated": axes.calibrated,
            },
            "motion": {
                "draw_feed": motion.draw_feed,
                "travel_feed": motion.travel_feed,
                "max_feed": motion.max_feed,
                "max_accel": motion.max_accel,
                "simplify": motion.simplify,
                "join": motion.join,
            },
            "link": { "port": link.port, "baudrate": link.baudrate, "rx_budget": link.rx_budget },
            "original_g54": self.original_g54,
            "original_idle_delay": self.original_idle_delay,
            "hold_motors": self.hold_motors,
            "go_home": self.go_home,
        })
    }

    /// A copy with (nested) values replaced.
    ///
    /// # Errors
    ///
    /// For unknown fields, and when the result is no valid profile.
    pub fn patched(&self, patch: &Value) -> Result<Self, ProfileError> {
        if !patch.is_object() {
            return Err(ProfileError::new("expected an object"));
        }
        Self::from_json(merge(self.to_json(), patch))
    }
}

/// The base with the values of the patch; objects within objects are merged, everything else is replaced.
pub(super) fn merge(base: Value, patch: &Value) -> Value {
    match (base, patch) {
        (Value::Object(mut base), Value::Object(patch)) => {
            for (name, value) in patch {
                let merged = match base.get_mut(name) {
                    Some(old) if old.is_object() && value.is_object() => merge(old.take(), value),
                    _ => value.clone(),
                };
                base.insert(name.clone(), merged);
            }
            Value::Object(base)
        }
        (_, patch) => patch.clone(),
    }
}

/// The fields a profile has, and those it does not have: of a newer version.
pub(super) fn split(data: Object) -> (Object, Object) {
    split_as(&MachineProfile::default().to_json(), data)
}

fn split_as(shape: &Value, data: Object) -> (Object, Object) {
    let (mut known, mut unknown) = (Object::new(), Object::new());
    for (name, value) in data {
        match (shape.get(&name), value) {
            (None, value) => {
                unknown.insert(name, value);
            }
            (Some(part @ Value::Object(_)), Value::Object(fields)) => {
                let (mine, more) = split_as(part, fields);
                known.insert(name.clone(), Value::Object(mine));
                if !more.is_empty() {
                    unknown.insert(name, Value::Object(more));
                }
            }
            (Some(_), value) => {
                known.insert(name, value);
            }
        }
    }
    (known, unknown)
}
