//! The Doom engine, rewritten in safe Rust from doomgeneric (ref/doomgeneric).
//!
//! The C original is the specification: every frame, sound and game-state
//! value the harness reports must be identical to what ref/ reports for the
//! same script. See spec/HARNESS.md.
#![forbid(unsafe_code)]

pub mod angle;
pub mod bsp;
pub mod ceiling;
pub mod doors;
pub mod dump;
pub mod enemy;
pub mod finish;
pub mod fixed;
pub mod floor;
pub mod game;
pub mod info;
pub mod inter;
pub mod level;
pub mod lights;
pub mod map;
pub mod mainloop;
pub mod maputl;
pub mod mobj;
pub mod monsters;
pub mod plats;
pub mod pspr;
pub mod random;
pub mod rdata;
pub mod sight;
pub mod sound;
pub mod sounds;
pub mod spec;
pub mod switch;
pub mod tables;
pub mod telept;
mod tables_data;
pub mod trace;
pub mod user;
pub mod video;
pub mod view;
pub mod wad;
pub mod world;
