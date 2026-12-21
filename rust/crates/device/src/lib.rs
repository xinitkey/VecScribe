//! The plotter's side of VecScribe: `device/` of the Python version.
//!
//! The simulated board is a machine without input and output of its own: bytes and time go in, bytes come out, so
//! the same conversations can be held with the Python version and compared to the byte. The link and the controller
//! work in plain threads, as in Python: a task of an async runtime may change its thread, and keeping the computer
//! awake is tied to a thread on Windows.

pub mod awake;
pub mod bridge;
pub mod codes;
pub mod grbl;
pub mod guard;
pub mod guardian;
pub mod job;
pub mod link;
pub mod plotter;
pub mod ports;
pub mod simulator;
pub mod system;
pub mod transport;
pub mod unfinished;
