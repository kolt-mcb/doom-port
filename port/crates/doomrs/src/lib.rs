//! The Doom engine, rewritten in safe Rust from doomgeneric (ref/doomgeneric).
//!
//! The C original is the specification: every frame, sound and game-state
//! value the harness reports must be identical to what ref/ reports for the
//! same script. See spec/HARNESS.md.
#![forbid(unsafe_code)]

pub mod angle;
pub mod bsp;
pub mod dump;
pub mod fixed;
pub mod game;
pub mod info;
pub mod level;
pub mod maputl;
pub mod play;
pub mod pmap;
pub mod random;
pub mod rdata;
pub mod sight;
pub mod sim;
pub mod sound;
pub mod sounds;
pub mod spec;
pub mod tables;
mod tables_data;
pub mod trace;
pub mod video;
pub mod wad;
pub mod world;
