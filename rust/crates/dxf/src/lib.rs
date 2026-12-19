//! DXF drawings as lines for the pen: `_read_dxf` of VecScribe for Python, with the parts of ezdxf it uses.
//!
//! ezdxf reads the file, resolves layers, line types and blocks, and breaks every entity into lines, curves, filled
//! areas and text; VecScribe collects them on its sheet. Both are ported here, number for number.

#![allow(missing_docs)]

mod codepages;
mod composite;
mod database;
pub mod doc;
mod factory;
pub mod frontend;
pub mod hatch;
mod leader;
pub mod loader;
pub mod math;
pub mod mesh;
pub mod mline;
pub mod mtext;
pub mod objects;
pub mod path;
mod proxy;
mod rare;
pub mod spline;
mod technical;
pub mod text;
pub mod text_layout;
mod trace;
pub mod transform;
