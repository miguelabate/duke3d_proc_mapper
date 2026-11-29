//! The only tile numbers milestone 1 is allowed to hardcode.
//!
//! Each value is copied from EDuke32's `names.h`. Provenance, and why these
//! tiles are safe to stand on, is in `docs/verify.md`. Do not add a picnum
//! here without a `names.h` line.

use crate::units::PicNum;

/// `BRICK` — `vendor-ref/eduke32/source/duke3d/src/names.h` line 207:
/// `#define BRICK 626`.
///
/// Used for the room's wall, floor, and ceiling. It is a named texture and,
/// unlike `FLOORSLIME` / `FLOORPLASMA` / `HURTRAIL`, the Duke source consulted
/// for this milestone does not treat it as a damaging floor or a breakable wall.
pub const BRICK: PicNum = PicNum::new(626);

/// `NUKEBUTTON` — `names.h` line 96: `#define NUKEBUTTON 142`.
///
/// The level-exit switch. Pressing Open on it ends the level when `pal` is 0.
/// Provenance and the lotag/cstat the shipping maps use are in `docs/verify.md`.
pub const NUKEBUTTON: PicNum = PicNum::new(142);
