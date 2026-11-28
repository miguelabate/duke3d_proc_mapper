//! Library for Duke Nukem 3D Build version 7 maps.
//!
//! Milestone 1 is the map reader/writer and one hand-built room. Milestone 2
//! joins two rooms with a corridor and reciprocal portals. Later milestones
//! add layout, decoration, and catalogs. Nothing in this crate reads the
//! filesystem except [`mapfile`].

#![deny(unsafe_code)]

pub mod fixture;
pub mod geometry;
pub mod mapfile;
pub mod portals;
pub mod room;
pub mod two_rooms;
pub mod units;
pub mod validate;

pub use mapfile::Map;
pub use room::single_room;
pub use two_rooms::two_rooms;
pub use validate::{validate, ValidationError};
