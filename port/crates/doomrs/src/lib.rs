//! The Doom engine, rewritten in safe Rust from doomgeneric (ref/doomgeneric).
//!
//! The C original is the specification: every frame, sound and game-state
//! value the harness reports must be identical to what ref/ reports for the
//! same script. See spec/HARNESS.md.
#![forbid(unsafe_code)]

pub mod fixed;
pub mod geom;
pub mod random;
pub mod tables;
pub mod trace;
pub mod video;
pub mod wad;
