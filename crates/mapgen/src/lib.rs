//! Library for Duke Nukem 3D Build version 7 maps.
//!
//! Milestone 1 is the map reader/writer and one hand-built room. Milestone 2
//! joins two rooms with a corridor and reciprocal portals. Milestone 3 places
//! rooms with a BSP and connects them by a spanning tree plus extra loops.
//! Milestone 4 adds the header start's exit: a nuke-button sprite in the
//! farthest room, and the validator checks that go with it. Milestone 5 loads
//! catalogs from text the caller already read; it does not place sprites or
//! change the fixture tiles. Milestone 6 builds a draft catalog in memory
//! from `names.h`, optional CON text, a pattern table, and maps the caller
//! already parsed. Milestone 7 populates a generated map with catalog-driven
//! enemies, pickups, and decor when a catalog is supplied. Milestone 9 parses
//! the `generate --config` TOML text (the CLI owns file I/O and path
//! resolution). Nothing in this crate reads the filesystem except [`mapfile`].

#![deny(unsafe_code)]

pub mod art;
pub mod catalog;
pub mod config;
pub mod exit;
pub mod fixture;
pub mod gallery;
pub mod geometry;
pub mod grp;
pub mod layout;
pub mod mapfile;
pub mod params;
pub mod populate;
pub mod portals;
pub mod room;
pub mod two_rooms;
pub mod units;
pub mod validate;

pub use layout::{generate, generate_with_catalog};
pub use mapfile::Map;
pub use params::{
    GenerateError, GenerateParams, DEFAULT_DIFFICULTY, DEFAULT_ROOM_MAX, DEFAULT_ROOM_MIN,
    MIN_ROOM_TILES,
};
pub use room::single_room;
pub use two_rooms::two_rooms;
pub use validate::{validate, validate_with_context, ValidationContext, ValidationError};
