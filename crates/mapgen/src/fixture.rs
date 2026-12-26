//! Verified fixture tile and engine-mechanism numbers.
//!
//! Each value is copied from EDuke32's `names.h` or game headers; provenance
//! is in `docs/verify.md`. Do not add a picnum here without a source line.
//! Gameplay textures/sprites still come from catalogs; the constants here are
//! the fixture surfaces, the exit button, and the structural companions a
//! working Duke door/lock/secret needs (mx8).

use crate::units::PicNum;

/// `BRICK` — `vendor-ref/eduke32/source/duke3d/src/names.h` line 207:
/// `#define BRICK 626`.
///
/// Used for the room's wall, floor, and ceiling. It is a named texture and,
/// unlike `FLOORSLIME` / `FLOORPLASMA` / `HURTRAIL`, the Duke source consulted
/// for this milestone does not treat it as a damaging floor or a breakable wall.
pub const BRICK: PicNum = PicNum::new(626);

/// `DOORTILE1` — `names.h` line 100: `#define DOORTILE1 152`.
///
/// Stock door face texture. `CheckDoorTile` (`sector.cpp` lines 148-176) lists
/// it as a door tile, and the M8 playtest found doors indistinguishable from
/// walls when they carried the wall tile. Used only on door sectors and their
/// adjacent portal faces; ordinary walls keep the theme/fixture tile.
pub const DOORTILE1: PicNum = PicNum::new(152);

/// `NUKEBUTTON` — `names.h` line 96: `#define NUKEBUTTON 142`.
///
/// The level-exit switch. Pressing Open on it ends the level when `pal` is 0.
/// Provenance and the lotag/cstat the shipping maps use are in `docs/verify.md`.
pub const NUKEBUTTON: PicNum = PicNum::new(142);

/// `ACTIVATOR` — `names.h` line 24: `#define ACTIVATOR 2`.
/// A STAT_ACTIVATOR companion that operates the sector containing it when a
/// switch with the same lotag is used.
pub const ACTIVATOR: PicNum = PicNum::new(2);

/// `ACTIVATORLOCKED` — `names.h` line 26: `#define ACTIVATORLOCKED 4`.
/// At spawn (`game.cpp` `A_Spawn`) it locks its sector by OR-ing 16384 into
/// the sector lotag; operating a matching switch toggles the lock bit.
pub const ACTIVATORLOCKED: PicNum = PicNum::new(4);

/// `ACCESSCARD` — `names.h` line 66: `#define ACCESSCARD 60`.
/// Key pickup; `pal` selects blue (0), red (21), or yellow (23).
pub const ACCESSCARD: PicNum = PicNum::new(60);

/// `ACCESSSWITCH` — `names.h` line 90: `#define ACCESSSWITCH 130`.
/// Keycard switch; `pal` must match the key and `lotag` links to the
/// activator in the locked door sector.
pub const ACCESSSWITCH: PicNum = PicNum::new(130);

/// `ACCESSSWITCH2` — `names.h` line 113: `#define ACCESSSWITCH2 170`.
/// Second access-switch tile; same keycard behavior.
pub const ACCESSSWITCH2: PicNum = PicNum::new(170);

/// `ST_20_CEILING_DOOR` — `source/duke3d/src/game.h` line 546.
/// Door sector lotag 20: ceiling moves from floor level (`ceilingz ==
/// floorz` when closed) up to the neighboring ceiling when opened.
pub const ST_CEILING_DOOR: i16 = 20;

/// `ST_20_CEILING_DOOR` | lock bit 14 (`16384`). `game.cpp` `A_Spawn`
/// ACTIVATORLOCKED ORs this bit into its sector's lotag at level start;
/// `P_CheckSectors` refuses to operate a sector while bit 14 is set.
pub const ST_DOOR_LOCK_BIT: i16 = 16384;

/// Secret-room sector lotag (`P_CheckSectors` case 32767, `premap.cpp`
/// "Found a secret room", Mapster32 help `32767 : Secret Room`).
pub const ST_SECRET_ROOM: i16 = 32767;
