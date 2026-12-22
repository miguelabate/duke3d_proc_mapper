//! Build map version 7 reader and writer.
//!
//! The on-disk layout is the one `saveboard` writes and `engineLoadBoard`
//! reads (`vendor-ref/eduke32/source/build/src/engine.cpp`). Field order and
//! offsets were checked with `offsetof` against `sectortypev7`, `walltypev7`,
//! and `spritetypev7` in `source/build/include/buildtypes.h`. The results are
//! recorded in `docs/verify.md`.
//!
//! Serialization is manual little-endian. A `#[repr(C)]` struct is not the
//! wire format: host endianness and padding must not leak into the file.
//! Struct sizes are still asserted (sector 40, wall 32, sprite 44).
//!
//! This module is the only library code that touches the filesystem. Parsing
//! a byte slice does not.

use std::fs;
use std::path::Path;

use crate::units::{BuildAngle, BuildXy, PicNum, ScaledZ};

/// Classic v7 map version. `engineLoadBoard` accepts 7 (and, in some builds,
/// 8/9); this crate writes and reads 7 only.
pub const MAP_VERSION: i32 = 7;

/// `MAXSECTORSV7` in `source/build/include/build.h`.
pub const MAX_SECTORS: usize = 1024;
/// `MAXWALLSV7`.
pub const MAX_WALLS: usize = 8192;
/// `MAXSPRITESV7`.
pub const MAX_SPRITES: usize = 4096;

/// `sizeof(sectortypev7)`.
pub const SECTOR_BYTES: usize = 40;
/// `sizeof(walltypev7)`.
pub const WALL_BYTES: usize = 32;
/// `sizeof(spritetypev7)`.
pub const SPRITE_BYTES: usize = 44;

/// Bytes before the sector count: version, start x/y/z, angle, start sector.
/// `saveboard` writes these as 4+4+4+4+2+2.
pub const HEADER_BYTES: usize = 20;

/// `CSTAT_WALL_BLOCK` (bit 0) in `buildtypes.h`. Blocks movement (`clipmove`).
pub const CSTAT_WALL_BLOCK: u16 = 1;
/// `CSTAT_WALL_BLOCK_HITSCAN` (bit 6). Blocks shots.
pub const CSTAT_WALL_BLOCK_HITSCAN: u16 = 1 << 6;
/// `CSTAT_WALL_MASKED` (bit 4). Draws `overpicnum` as a see-through mask.
/// An opening must leave this clear: the next sector shows through, not a mask.
pub const CSTAT_WALL_MASKED: u16 = 1 << 4;

/// `CSTAT_SPRITE_BLOCK` (bit 0) in `buildtypes.h`. `CLIPMASK0`'s sprite mask
/// is this bit, so a hitscan with that mask stops on the sprite instead of
/// the wall behind it.
pub const CSTAT_SPRITE_BLOCK: u16 = 1;
/// `CSTAT_SPRITE_BLOCK_HITSCAN` (bit 8). Hitscan shots stop on the sprite.
/// Blocking decor in `A_Spawn` gets `cstat = 257`, which is this bit plus
/// [`CSTAT_SPRITE_BLOCK`].
pub const CSTAT_SPRITE_BLOCK_HITSCAN: u16 = 1 << 8;
/// `CSTAT_SPRITE_ALIGNMENT_WALL` (bit 4). The sprite is flat, not a face sprite.
pub const CSTAT_SPRITE_ALIGNMENT_WALL: u16 = 1 << 4;
/// `CSTAT_SPRITE_ONE_SIDED` (bit 6). The back of a wall sprite is not drawn.
pub const CSTAT_SPRITE_ONE_SIDED: u16 = 1 << 6;

/// `MAXSTATUS` in `build.h`. `G_SpawnAllSprites` only calls `A_Spawn` when
/// `statnum < MAXSTATUS`. A sprite stored at 1024 is not in the world.
pub const MAX_STATUS: i16 = 1024;

/// Editor default for a new sector or wall `extra` (`build.cpp`: `extra = -1`).
/// Not a lotag. The game treats wall `extra` as unused until premap sets it.
pub const EXTRA_NONE: i16 = -1;

/// `MAXTILES` in `build.h`. A picnum at or above this is illegal for a sprite
/// (`check_sprite` removes it).
pub const MAX_TILES: i32 = 30720;

#[derive(Debug, thiserror::Error)]
pub enum MapError {
    #[error("unsupported map version {0} (only version 7 is supported)")]
    UnsupportedVersion(i32),
    #[error("map has {count} {kind}, which exceeds the classic v7 limit of {limit}")]
    LimitExceeded {
        kind: &'static str,
        count: usize,
        limit: usize,
    },
    #[error(
        "truncated map at offset {offset}: needed {expected} more bytes, {available} available"
    )]
    Truncated {
        offset: usize,
        expected: usize,
        available: usize,
    },
    #[error("I/O error while accessing a map file: {0}")]
    Io(#[from] std::io::Error),
}

/// Player 1 start, stored in the map header. There is no start sprite.
///
/// `engineLoadBoard` writes these fields into the caller's position, angle,
/// and current sector. Duke's `premap.cpp` passes player 0's `pos` for that.
/// `G_ResetAllPlayers` then inserts the in-game `APLAYER` sprite at that
/// position. A map does not need an `APLAYER` sprite of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerStart {
    pub x: BuildXy,
    pub y: BuildXy,
    pub z: ScaledZ,
    pub angle: BuildAngle,
    pub sector: i16,
}

/// One v7 sector. Fields are in on-disk order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sector {
    pub wallptr: i16,
    pub wallnum: i16,
    pub ceiling_z: ScaledZ,
    pub floor_z: ScaledZ,
    pub ceiling_stat: u16,
    pub floor_stat: u16,
    pub ceiling_picnum: PicNum,
    pub ceiling_heinum: i16,
    pub ceiling_shade: i8,
    pub ceiling_pal: u8,
    pub ceiling_xpanning: u8,
    pub ceiling_ypanning: u8,
    pub floor_picnum: PicNum,
    pub floor_heinum: i16,
    pub floor_shade: i8,
    pub floor_pal: u8,
    pub floor_xpanning: u8,
    pub floor_ypanning: u8,
    pub visibility: u8,
    /// EDuke32's name for the byte Ken's notes call `filler`.
    pub fog_pal: u8,
    pub lotag: i16,
    pub hitag: i16,
    pub extra: i16,
}

/// One v7 wall. `point2` is the next point in this sector's loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Wall {
    pub x: BuildXy,
    pub y: BuildXy,
    pub point2: i16,
    pub nextwall: i16,
    pub nextsector: i16,
    pub cstat: u16,
    pub picnum: PicNum,
    pub overpicnum: PicNum,
    pub shade: i8,
    pub pal: u8,
    pub xrepeat: u8,
    pub yrepeat: u8,
    pub xpanning: u8,
    pub ypanning: u8,
    pub lotag: i16,
    pub hitag: i16,
    pub extra: i16,
}

/// One v7 sprite. Milestone 1's room has none; the type exists so real maps
/// can round-trip.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sprite {
    pub x: BuildXy,
    pub y: BuildXy,
    pub z: ScaledZ,
    pub cstat: u16,
    pub picnum: PicNum,
    pub shade: i8,
    pub pal: u8,
    pub clipdist: u8,
    /// EDuke32's name for the byte Ken's notes call `filler`.
    pub blend: u8,
    pub xrepeat: u8,
    pub yrepeat: u8,
    pub xoffset: i8,
    pub yoffset: i8,
    pub sectnum: i16,
    pub statnum: i16,
    pub ang: i16,
    pub owner: i16,
    pub xvel: i16,
    pub yvel: i16,
    pub zvel: i16,
    pub lotag: i16,
    pub hitag: i16,
    pub extra: i16,
}

/// A version 7 map: header, then sectors, walls, and sprites.
///
/// The writer is a serializer. It checks classic limits and the version, and
/// it does not run the gameplay validator. [`crate::room::single_room`] and
/// [`crate::two_rooms::two_rooms`] validate before returning a map.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Map {
    pub version: i32,
    pub start: PlayerStart,
    pub sectors: Vec<Sector>,
    pub walls: Vec<Wall>,
    pub sprites: Vec<Sprite>,
}

impl Map {
    /// Parse a v7 map. Bytes after the sprite array are ignored, matching
    /// `engineLoadBoard` (it warns and drops them on the next save).
    pub fn read_bytes(data: &[u8]) -> Result<Self, MapError> {
        let mut reader = Reader::new(data);
        // `engineLoadBoard` reads the version first, byte-swaps it, and
        // rejects anything other than a supported version. We only accept 7.
        let version = reader.i32()?;
        if version != MAP_VERSION {
            return Err(MapError::UnsupportedVersion(version));
        }

        // `enginePrepareLoadBoard` reads the player start immediately after
        // the version, and only for binary (non map-text) maps.
        let start = PlayerStart {
            x: BuildXy::new(reader.i32()?),
            y: BuildXy::new(reader.i32()?),
            z: ScaledZ::new(reader.i32()?),
            angle: BuildAngle::new(reader.i16()?),
            sector: reader.i16()?,
        };

        let num_sectors = read_count(&mut reader, MAX_SECTORS, "sectors")?;
        let mut sectors = Vec::with_capacity(num_sectors);
        for _ in 0..num_sectors {
            sectors.push(read_sector(&mut reader)?);
        }

        let num_walls = read_count(&mut reader, MAX_WALLS, "walls")?;
        let mut walls = Vec::with_capacity(num_walls);
        for _ in 0..num_walls {
            walls.push(read_wall(&mut reader)?);
        }

        let num_sprites = read_count(&mut reader, MAX_SPRITES, "sprites")?;
        let mut sprites = Vec::with_capacity(num_sprites);
        for _ in 0..num_sprites {
            sprites.push(read_sprite(&mut reader)?);
        }

        Ok(Self {
            version,
            start,
            sectors,
            walls,
            sprites,
        })
    }

    /// Read a v7 map from `path`.
    pub fn read_from(path: &Path) -> Result<Self, MapError> {
        let data = fs::read(path)?;
        Self::read_bytes(&data)
    }

    /// Serialize in the order `saveboard` uses. Fails if the version is not 7
    /// or a classic limit is exceeded. Does not create parent directories.
    pub fn write_bytes(&self) -> Result<Vec<u8>, MapError> {
        if self.version != MAP_VERSION {
            return Err(MapError::UnsupportedVersion(self.version));
        }
        let num_sectors = check_count(self.sectors.len(), MAX_SECTORS, "sectors")?;
        let num_walls = check_count(self.walls.len(), MAX_WALLS, "walls")?;
        let num_sprites = check_count(self.sprites.len(), MAX_SPRITES, "sprites")?;

        let mut out = Vec::with_capacity(
            HEADER_BYTES
                + 2
                + self.sectors.len() * SECTOR_BYTES
                + 2
                + self.walls.len() * WALL_BYTES
                + 2
                + self.sprites.len() * SPRITE_BYTES,
        );
        push_i32(&mut out, self.version);
        push_i32(&mut out, self.start.x.get());
        push_i32(&mut out, self.start.y.get());
        push_i32(&mut out, self.start.z.get());
        push_i16(&mut out, self.start.angle.get());
        push_i16(&mut out, self.start.sector);
        push_u16(&mut out, num_sectors);
        for sector in &self.sectors {
            write_sector(&mut out, sector);
        }
        push_u16(&mut out, num_walls);
        for wall in &self.walls {
            write_wall(&mut out, wall);
        }
        push_u16(&mut out, num_sprites);
        for sprite in &self.sprites {
            write_sprite(&mut out, sprite);
        }
        Ok(out)
    }

    /// Write the map to `path`, replacing any file already there.
    pub fn write_to(&self, path: &Path) -> Result<(), MapError> {
        let bytes = self.write_bytes()?;
        fs::write(path, bytes)?;
        Ok(())
    }
}

fn read_count(
    reader: &mut Reader<'_>,
    limit: usize,
    kind: &'static str,
) -> Result<usize, MapError> {
    // The engine reads the count as a little-endian int16 and then rejects
    // `(unsigned)count >= MAX + 1`, so the largest accepted count is MAX itself.
    let count = reader.u16()? as usize;
    if count > limit {
        return Err(MapError::LimitExceeded { kind, count, limit });
    }
    Ok(count)
}

fn check_count(len: usize, limit: usize, kind: &'static str) -> Result<u16, MapError> {
    if len > limit {
        return Err(MapError::LimitExceeded {
            kind,
            count: len,
            limit,
        });
    }
    // `limit` fits in u16 (the largest is 8192), so the cast cannot truncate.
    Ok(len as u16)
}

fn read_sector(reader: &mut Reader<'_>) -> Result<Sector, MapError> {
    // Offsets in comments are `offsetof(usectortypev7, field)` from buildtypes.h.
    Ok(Sector {
        wallptr: reader.i16()?,                     // 0
        wallnum: reader.i16()?,                     // 2
        ceiling_z: ScaledZ::new(reader.i32()?),     // 4
        floor_z: ScaledZ::new(reader.i32()?),       // 8
        ceiling_stat: reader.u16()?,                // 12
        floor_stat: reader.u16()?,                  // 14
        ceiling_picnum: PicNum::new(reader.i16()?), // 16
        ceiling_heinum: reader.i16()?,              // 18
        ceiling_shade: reader.i8()?,                // 20
        ceiling_pal: reader.u8()?,                  // 21
        ceiling_xpanning: reader.u8()?,             // 22
        ceiling_ypanning: reader.u8()?,             // 23
        floor_picnum: PicNum::new(reader.i16()?),   // 24
        floor_heinum: reader.i16()?,                // 26
        floor_shade: reader.i8()?,                  // 28
        floor_pal: reader.u8()?,                    // 29
        floor_xpanning: reader.u8()?,               // 30
        floor_ypanning: reader.u8()?,               // 31
        visibility: reader.u8()?,                   // 32
        fog_pal: reader.u8()?,                      // 33
        lotag: reader.i16()?,                       // 34
        hitag: reader.i16()?,                       // 36
        extra: reader.i16()?,                       // 38
    })
}

fn write_sector(out: &mut Vec<u8>, sector: &Sector) {
    let start = out.len();
    push_i16(out, sector.wallptr);
    push_i16(out, sector.wallnum);
    push_i32(out, sector.ceiling_z.get());
    push_i32(out, sector.floor_z.get());
    push_u16(out, sector.ceiling_stat);
    push_u16(out, sector.floor_stat);
    push_i16(out, sector.ceiling_picnum.get());
    push_i16(out, sector.ceiling_heinum);
    push_i8(out, sector.ceiling_shade);
    push_u8(out, sector.ceiling_pal);
    push_u8(out, sector.ceiling_xpanning);
    push_u8(out, sector.ceiling_ypanning);
    push_i16(out, sector.floor_picnum.get());
    push_i16(out, sector.floor_heinum);
    push_i8(out, sector.floor_shade);
    push_u8(out, sector.floor_pal);
    push_u8(out, sector.floor_xpanning);
    push_u8(out, sector.floor_ypanning);
    push_u8(out, sector.visibility);
    push_u8(out, sector.fog_pal);
    push_i16(out, sector.lotag);
    push_i16(out, sector.hitag);
    push_i16(out, sector.extra);
    debug_assert_eq!(out.len() - start, SECTOR_BYTES);
}

fn read_wall(reader: &mut Reader<'_>) -> Result<Wall, MapError> {
    Ok(Wall {
        x: BuildXy::new(reader.i32()?),         // 0
        y: BuildXy::new(reader.i32()?),         // 4
        point2: reader.i16()?,                  // 8
        nextwall: reader.i16()?,                // 10
        nextsector: reader.i16()?,              // 12
        cstat: reader.u16()?,                   // 14
        picnum: PicNum::new(reader.i16()?),     // 16
        overpicnum: PicNum::new(reader.i16()?), // 18
        shade: reader.i8()?,                    // 20
        pal: reader.u8()?,                      // 21
        xrepeat: reader.u8()?,                  // 22
        yrepeat: reader.u8()?,                  // 23
        xpanning: reader.u8()?,                 // 24
        ypanning: reader.u8()?,                 // 25
        lotag: reader.i16()?,                   // 26
        hitag: reader.i16()?,                   // 28
        extra: reader.i16()?,                   // 30
    })
}

fn write_wall(out: &mut Vec<u8>, wall: &Wall) {
    let start = out.len();
    push_i32(out, wall.x.get());
    push_i32(out, wall.y.get());
    push_i16(out, wall.point2);
    push_i16(out, wall.nextwall);
    push_i16(out, wall.nextsector);
    push_u16(out, wall.cstat);
    push_i16(out, wall.picnum.get());
    push_i16(out, wall.overpicnum.get());
    push_i8(out, wall.shade);
    push_u8(out, wall.pal);
    push_u8(out, wall.xrepeat);
    push_u8(out, wall.yrepeat);
    push_u8(out, wall.xpanning);
    push_u8(out, wall.ypanning);
    push_i16(out, wall.lotag);
    push_i16(out, wall.hitag);
    push_i16(out, wall.extra);
    debug_assert_eq!(out.len() - start, WALL_BYTES);
}

fn read_sprite(reader: &mut Reader<'_>) -> Result<Sprite, MapError> {
    Ok(Sprite {
        x: BuildXy::new(reader.i32()?),     // 0
        y: BuildXy::new(reader.i32()?),     // 4
        z: ScaledZ::new(reader.i32()?),     // 8
        cstat: reader.u16()?,               // 12
        picnum: PicNum::new(reader.i16()?), // 14
        shade: reader.i8()?,                // 16
        pal: reader.u8()?,                  // 17
        clipdist: reader.u8()?,             // 18
        blend: reader.u8()?,                // 19
        xrepeat: reader.u8()?,              // 20
        yrepeat: reader.u8()?,              // 21
        xoffset: reader.i8()?,              // 22
        yoffset: reader.i8()?,              // 23
        sectnum: reader.i16()?,             // 24
        statnum: reader.i16()?,             // 26
        ang: reader.i16()?,                 // 28
        owner: reader.i16()?,               // 30
        xvel: reader.i16()?,                // 32
        yvel: reader.i16()?,                // 34
        zvel: reader.i16()?,                // 36
        lotag: reader.i16()?,               // 38
        hitag: reader.i16()?,               // 40
        extra: reader.i16()?,               // 42
    })
}

fn write_sprite(out: &mut Vec<u8>, sprite: &Sprite) {
    let start = out.len();
    push_i32(out, sprite.x.get());
    push_i32(out, sprite.y.get());
    push_i32(out, sprite.z.get());
    push_u16(out, sprite.cstat);
    push_i16(out, sprite.picnum.get());
    push_i8(out, sprite.shade);
    push_u8(out, sprite.pal);
    push_u8(out, sprite.clipdist);
    push_u8(out, sprite.blend);
    push_u8(out, sprite.xrepeat);
    push_u8(out, sprite.yrepeat);
    push_i8(out, sprite.xoffset);
    push_i8(out, sprite.yoffset);
    push_i16(out, sprite.sectnum);
    push_i16(out, sprite.statnum);
    push_i16(out, sprite.ang);
    push_i16(out, sprite.owner);
    push_i16(out, sprite.xvel);
    push_i16(out, sprite.yvel);
    push_i16(out, sprite.zvel);
    push_i16(out, sprite.lotag);
    push_i16(out, sprite.hitag);
    push_i16(out, sprite.extra);
    debug_assert_eq!(out.len() - start, SPRITE_BYTES);
}

fn push_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u8(out: &mut Vec<u8>, value: u8) {
    out.push(value);
}

fn push_i8(out: &mut Vec<u8>, value: i8) {
    out.push(value as u8);
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], MapError> {
        let available = self.data.len().saturating_sub(self.pos);
        if available < n {
            return Err(MapError::Truncated {
                offset: self.pos,
                expected: n,
                available,
            });
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.data[start..self.pos])
    }

    fn i32(&mut self) -> Result<i32, MapError> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u16(&mut self) -> Result<u16, MapError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, MapError> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn u8(&mut self) -> Result<u8, MapError> {
        Ok(self.take(1)?[0])
    }

    fn i8(&mut self) -> Result<i8, MapError> {
        let b = self.take(1)?;
        Ok(i8::from_le_bytes([b[0]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_map() -> Map {
        Map {
            version: MAP_VERSION,
            start: PlayerStart {
                x: BuildXy::new(0),
                y: BuildXy::new(0),
                z: ScaledZ::new(0),
                angle: BuildAngle::new(0),
                sector: 0,
            },
            sectors: Vec::new(),
            walls: Vec::new(),
            sprites: Vec::new(),
        }
    }

    #[test]
    fn struct_sizes_match_the_engine() {
        assert_eq!(SECTOR_BYTES, 40);
        assert_eq!(WALL_BYTES, 32);
        assert_eq!(SPRITE_BYTES, 44);
        assert_eq!(HEADER_BYTES, 20);
        assert_eq!(MAX_SECTORS, 1024);
        assert_eq!(MAX_WALLS, 8192);
        assert_eq!(MAX_SPRITES, 4096);
    }

    #[test]
    fn one_of_each_serializes_to_the_engine_sizes() {
        let mut map = empty_map();
        map.sectors.push(odd_sector());
        map.walls.push(odd_wall());
        map.sprites.push(odd_sprite());
        let bytes = map.write_bytes().unwrap();
        let expected = HEADER_BYTES + 2 + SECTOR_BYTES + 2 + WALL_BYTES + 2 + SPRITE_BYTES;
        assert_eq!(bytes.len(), expected);
        let again = Map::read_bytes(&bytes).unwrap();
        assert_eq!(again, map);
    }

    #[test]
    fn sector_fields_land_on_verified_offsets() {
        let mut map = empty_map();
        map.sectors.push(odd_sector());
        let bytes = map.write_bytes().unwrap();
        let sector_at = HEADER_BYTES + 2;
        let sector = &bytes[sector_at..sector_at + SECTOR_BYTES];
        assert_eq!(sector.len(), SECTOR_BYTES);
        assert_eq!(&sector[0..2], &1i16.to_le_bytes());
        assert_eq!(&sector[2..4], &2i16.to_le_bytes());
        assert_eq!(&sector[4..8], &0x1111_1111i32.to_le_bytes());
        assert_eq!(&sector[8..12], &0x2222_2222i32.to_le_bytes());
        assert_eq!(&sector[12..14], &0x3333u16.to_le_bytes());
        assert_eq!(&sector[14..16], &0x4444u16.to_le_bytes());
        assert_eq!(&sector[16..18], &0x5555i16.to_le_bytes());
        assert_eq!(&sector[18..20], &0x6666i16.to_le_bytes());
        assert_eq!(sector[20], (-7i8) as u8);
        assert_eq!(sector[21], 8);
        assert_eq!(sector[22], 9);
        assert_eq!(sector[23], 10);
        assert_eq!(&sector[24..26], &0x0B0Bi16.to_le_bytes());
        assert_eq!(&sector[26..28], &0x0C0Ci16.to_le_bytes());
        assert_eq!(sector[28], (-13i8) as u8);
        assert_eq!(sector[29], 14);
        assert_eq!(sector[30], 15);
        assert_eq!(sector[31], 16);
        assert_eq!(sector[32], 17);
        assert_eq!(sector[33], 18);
        assert_eq!(&sector[34..36], &0x1313i16.to_le_bytes());
        assert_eq!(&sector[36..38], &0x1414i16.to_le_bytes());
        assert_eq!(&sector[38..40], &(-1i16).to_le_bytes());
    }

    #[test]
    fn wall_and_sprite_fields_land_on_verified_offsets() {
        let mut map = empty_map();
        map.walls.push(odd_wall());
        map.sprites.push(odd_sprite());
        // No sectors: the wall array still follows the sector count.
        let bytes = map.write_bytes().unwrap();
        let wall_at = HEADER_BYTES + 2 + 2;
        let wall = &bytes[wall_at..wall_at + WALL_BYTES];
        assert_eq!(&wall[0..4], &0x0102_0304i32.to_le_bytes());
        assert_eq!(&wall[4..8], &(-5i32).to_le_bytes());
        assert_eq!(&wall[8..10], &3i16.to_le_bytes());
        assert_eq!(&wall[10..12], &(-1i16).to_le_bytes());
        assert_eq!(&wall[12..14], &(-1i16).to_le_bytes());
        assert_eq!(&wall[14..16], &0xFFFFu16.to_le_bytes());
        assert_eq!(wall[20], (-9i8) as u8);
        assert_eq!(wall[22], 11);
        assert_eq!(wall[23], 12);
        assert_eq!(&wall[30..32], &(-1i16).to_le_bytes());

        let sprite_at = wall_at + WALL_BYTES + 2;
        let sprite = &bytes[sprite_at..sprite_at + SPRITE_BYTES];
        assert_eq!(&sprite[0..4], &7i32.to_le_bytes());
        assert_eq!(&sprite[4..8], &8i32.to_le_bytes());
        assert_eq!(&sprite[8..12], &(-9i32).to_le_bytes());
        assert_eq!(&sprite[12..14], &0x8001u16.to_le_bytes());
        assert_eq!(sprite[16], (-2i8) as u8);
        assert_eq!(sprite[19], 4);
        assert_eq!(sprite[22], (-5i8) as u8);
        assert_eq!(&sprite[42..44], &(-1i16).to_le_bytes());
    }

    #[test]
    fn awkward_values_round_trip() {
        let mut map = empty_map();
        map.start = PlayerStart {
            x: BuildXy::new(-4096),
            y: BuildXy::new(4096),
            z: ScaledZ::new(-2048),
            angle: BuildAngle::new(2047),
            sector: 0,
        };
        map.sectors.push(odd_sector());
        map.walls.push(odd_wall());
        map.sprites.push(odd_sprite());
        let bytes = map.write_bytes().unwrap();
        assert_eq!(Map::read_bytes(&bytes).unwrap(), map);
        // Trailing bytes are ignored, as the engine ignores them.
        let mut padded = bytes.clone();
        padded.extend_from_slice(&[0xAB, 0xCD]);
        assert_eq!(Map::read_bytes(&padded).unwrap(), map);
    }

    #[test]
    fn zero_sprites_write_a_count_and_nothing_else() {
        let map = empty_map();
        let bytes = map.write_bytes().unwrap();
        assert_eq!(bytes.len(), HEADER_BYTES + 2 + 2 + 2);
        assert_eq!(Map::read_bytes(&bytes).unwrap(), map);
    }

    #[test]
    fn truncated_and_wrong_version_are_errors() {
        assert!(matches!(
            Map::read_bytes(&[7, 0, 0]),
            Err(MapError::Truncated { .. })
        ));
        assert!(matches!(
            Map::read_bytes(&8i32.to_le_bytes()),
            Err(MapError::UnsupportedVersion(8))
        ));
    }

    #[test]
    fn limits_are_enforced_on_read_and_write() {
        let mut claimed = Vec::new();
        claimed.extend_from_slice(&MAP_VERSION.to_le_bytes());
        claimed.extend_from_slice(&[0; 16]); // start x/y/z, angle, sector
        claimed.extend_from_slice(&1025u16.to_le_bytes());
        assert!(matches!(
            Map::read_bytes(&claimed),
            Err(MapError::LimitExceeded {
                kind: "sectors",
                count: 1025,
                limit: MAX_SECTORS,
            })
        ));

        let mut map = empty_map();
        map.walls.resize(MAX_WALLS + 1, odd_wall());
        assert!(matches!(
            map.write_bytes(),
            Err(MapError::LimitExceeded { kind: "walls", .. })
        ));
    }

    fn odd_sector() -> Sector {
        Sector {
            wallptr: 1,
            wallnum: 2,
            ceiling_z: ScaledZ::new(0x1111_1111),
            floor_z: ScaledZ::new(0x2222_2222),
            ceiling_stat: 0x3333,
            floor_stat: 0x4444,
            ceiling_picnum: PicNum::new(0x5555),
            ceiling_heinum: 0x6666,
            ceiling_shade: -7,
            ceiling_pal: 8,
            ceiling_xpanning: 9,
            ceiling_ypanning: 10,
            floor_picnum: PicNum::new(0x0B0B),
            floor_heinum: 0x0C0C,
            floor_shade: -13,
            floor_pal: 14,
            floor_xpanning: 15,
            floor_ypanning: 16,
            visibility: 17,
            fog_pal: 18,
            lotag: 0x1313,
            hitag: 0x1414,
            extra: -1,
        }
    }

    fn odd_wall() -> Wall {
        Wall {
            x: BuildXy::new(0x0102_0304),
            y: BuildXy::new(-5),
            point2: 3,
            nextwall: -1,
            nextsector: -1,
            cstat: 0xFFFF,
            picnum: PicNum::new(6),
            overpicnum: PicNum::new(7),
            shade: -9,
            pal: 10,
            xrepeat: 11,
            yrepeat: 12,
            xpanning: 13,
            ypanning: 14,
            lotag: 15,
            hitag: 16,
            extra: -1,
        }
    }

    fn odd_sprite() -> Sprite {
        Sprite {
            x: BuildXy::new(7),
            y: BuildXy::new(8),
            z: ScaledZ::new(-9),
            cstat: 0x8001,
            picnum: PicNum::new(10),
            shade: -2,
            pal: 1,
            clipdist: 2,
            blend: 4,
            xrepeat: 5,
            yrepeat: 6,
            xoffset: -5,
            yoffset: 3,
            sectnum: 0,
            statnum: 1,
            ang: 512,
            owner: -1,
            xvel: 0,
            yvel: 1,
            zvel: -2,
            lotag: 3,
            hitag: 4,
            extra: -1,
        }
    }
}
