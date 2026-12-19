//! The machine profile: every number that belongs to one machine lives here.
//!
//! Geometry uses the axes and the travel, the program uses the pen and the motion, the connection uses the link.

mod data;
mod plain;
mod store;

pub use data::{Axes, Corner, Direction, Link, MachineProfile, Motion, Pen, PenMechanism, ProfileData};
pub use plain::ProfileError;
pub use store::{ProfileStore, StoreError, home_dir};
