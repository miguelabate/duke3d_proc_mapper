//! Minimal Build ART version 1 parser (pure, no I/O).
//!
//! The generator never reads game assets at generation time. `init-catalog
//! --art` uses [`parse_art_v1`] on user-supplied `TILES*.ART` files to harvest
//! each tile's `tilesiz[picnum].y` into `decor.toml`'s optional `tile_height`.
//! `tile-gallery` uses [`parse_art_v1_tiles`] to read the pixel payload too and
//! render a local HTML gallery.
//!
//! Verified format (`vendor-ref/eduke32/source/build/src/tiles.cpp`
//! `artReadHeader` lines 302-345 / `artReadManifest` lines 396-429, and
//! `source/build/doc/buildinf.txt` lines 25-106):
//!
//! ```text
//! i32 artversion = 1        (optionally preceded by "BUIL" "DRAT" magic)
//! i32 numtiles              (ignored by EDuke32's loader)
//! i32 localtilestart
//! i32 localtileend
//! i16 tilesizx[numtiles]
//! i16 tilesizy[numtiles]
//! u32 picanm[numtiles]
//! pixel data...             (one width*height byte block per non-empty tile,
//!                            in tile order, skipping 0x0 slots)
//! ```
//!
//! All integers are little-endian. The tile range is checked against
//! `MAXUSERTILES` (`MAXTILES - 256`, `build.h` line 95). Tiles with a zero
//! width or height are empty slots and are skipped, matching `artReadManifest`
//! (`tiles.cpp` lines 415-416) and `artPreloadFile` (`tiles.cpp` lines
//! 436-452). Pixel data is stored **column-major**: the byte for screen pixel
//! `(x, y)` is at `pixels[x * height + y]` (`buildinf.txt` lines 94-106;
//! `tiles.cpp` `artConvertRGB` line 819; `engine.cpp` line 2018; `tileCopySection`
//! lines 880-881). Palette index 255 is the transparent/masked color
//! (`tiles.cpp` lines 821-822; `build.h` / `polymost.cpp` line 2732).

use std::collections::BTreeMap;

use crate::mapfile::MAX_TILES;

/// `MAXUSERTILES` in `source/build/include/build.h` line 95.
pub const MAX_USER_TILES: i32 = MAX_TILES - 256;

/// Size of the fixed header after the optional `BUILDRAT` magic, in bytes.
pub const ART_V1_HEADER_BYTES: usize = 16;

/// ART animation type encoded in `picanm` bits 6-7 on disk (and in
/// `picanm_t.sf` bits 6-7 after `tileConvertAnimFormat`).
///
/// Verified in `source/build/include/build.h` lines 939-954 and
/// `source/build/src/tiles.cpp` lines 385-394.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimType {
    None,
    Oscillate,
    Forward,
    Backward,
}

impl std::fmt::Display for AnimType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnimType::None => f.write_str("no type"),
            AnimType::Oscillate => f.write_str("oscillate"),
            AnimType::Forward => f.write_str("forward"),
            AnimType::Backward => f.write_str("backward"),
        }
    }
}

/// Decoded `picanm` attributes for one tile.
///
/// The on-disk `u32` layout is documented in `buildinf.txt` lines 71-88:
/// bits 0-5 animate number, bits 6-7 animate type, bits 8-15 x offset,
/// bits 16-23 y offset, bits 24-27 animate speed. `tileConvertAnimFormat`
/// (`tiles.cpp:385-394`) copies those exact fields into `picanm_t`
/// (`build.h:963-968`): `num = disk & 63`, `xofs = (disk>>8)&255`,
/// `yofs = (disk>>16)&255`, `animtype = disk & 192`,
/// `speed = (disk>>24)&15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picanm {
    /// Animate number (0-63). The engine cycles through `num + 1` frames
    /// including this tile (`animateoffs`, `engine.cpp:2484-2507`).
    pub num: u8,
    /// Signed x offset byte.
    pub xofs: i8,
    /// Signed y offset byte.
    pub yofs: i8,
    /// Animation speed (0-15); the engine shifts the clock by this value.
    pub speed: u8,
    /// Animation type (bits 6-7 on disk).
    pub anim_type: AnimType,
}

impl Picanm {
    /// Decode the little-endian `picanm` word from an ART manifest.
    pub fn from_disk(raw: u32) -> Self {
        let num = (raw & 63) as u8;
        // The offsets are documented as signed chars in buildinf.txt:71-77
        // and stored as int8_t in picanm_t (build.h:965).
        let xofs = ((raw >> 8) & 0xFF) as u8 as i8;
        let yofs = ((raw >> 16) & 0xFF) as u8 as i8;
        let speed = ((raw >> 24) & 0x0F) as u8;
        let anim_type = match (raw >> 6) & 0x03 {
            0 => AnimType::None,
            1 => AnimType::Oscillate,
            2 => AnimType::Forward,
            3 => AnimType::Backward,
            _ => unreachable!("two bits cover every case"),
        };
        Self {
            num,
            xofs,
            yofs,
            speed,
            anim_type,
        }
    }

    /// Whether the tile asks for any animation attributes to be shown.
    pub fn has_animation_info(&self) -> bool {
        self.num > 0 || self.anim_type != AnimType::None
    }
}

/// One decoded non-empty ART tile. `pixels` is the raw palette-index payload
/// in column-major order: `pixels[x * height + y]` for pixel `(x, y)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtTile {
    pub width: u16,
    pub height: u16,
    pub picanm: Picanm,
    pub pixels: Vec<u8>,
}

/// Result of parsing a complete ART v1 file, including pixel payloads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedArt {
    /// Non-empty tiles keyed by picnum. Empty 0x0 slots are absent.
    pub tiles: BTreeMap<i16, ArtTile>,
    /// Number of 0x0 slots skipped while reading the manifest.
    pub empty_tiles: usize,
}

/// Why a byte slice is not a readable Build ART v1 file.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ArtError {
    #[error("ART data is too short: needed at least {needed} bytes, got {available}")]
    TooShort { needed: usize, available: usize },
    #[error("ART tile {picnum} pixel data is truncated: needed {needed} bytes through this tile, got {available}")]
    TileDataTooShort {
        picnum: i32,
        needed: usize,
        available: usize,
    },
    #[error("ART magic after BUIL is not DRAT")]
    BadMagic,
    #[error("ART version {0} is not 1")]
    BadVersion(i32),
    #[error("ART tile range {start}..={end} is reversed, negative, or exceeds MAXUSERTILES {max}")]
    BadTileRange { start: i32, end: i32, max: i32 },
    #[error("ART tile {picnum} has a negative size {width}x{height}")]
    NegativeTileSize {
        picnum: i32,
        width: i16,
        height: i16,
    },
}

struct ManifestTile {
    picnum: i32,
    width: i16,
    height: i16,
    picanm_raw: u32,
}

struct Manifest {
    tiles: Vec<ManifestTile>,
    empty_tiles: usize,
    data_start: usize,
}

/// Parse the ART v1 header and manifest, returning each non-empty tile's
/// height in pixels keyed by picnum. The pixel payload is ignored.
pub fn parse_art_v1(bytes: &[u8]) -> Result<BTreeMap<i16, u16>, ArtError> {
    let manifest = parse_manifest(bytes)?;
    let mut heights = BTreeMap::new();
    for tile in manifest.tiles {
        heights.insert(
            i16::try_from(tile.picnum).expect("validated against MAXUSER_TILES"),
            tile.height as u16,
        );
    }
    Ok(heights)
}

/// Parse a complete Build ART v1 file, including each non-empty tile's pixel
/// payload. Empty 0x0 tiles are skipped and counted in `empty_tiles`.
///
/// Tiles are stored in file order after the manifest; empty slots occupy no
/// bytes, matching `artPreloadFile` (`tiles.cpp:436-452`).
pub fn parse_art_v1_tiles(bytes: &[u8]) -> Result<ParsedArt, ArtError> {
    let manifest = parse_manifest(bytes)?;
    let mut tiles = BTreeMap::new();
    let mut offset = manifest.data_start;

    for tile in manifest.tiles {
        let width = tile.width as usize;
        let height = tile.height as usize;
        let size = width
            .checked_mul(height)
            .ok_or(ArtError::TileDataTooShort {
                picnum: tile.picnum,
                needed: usize::MAX,
                available: bytes.len(),
            })?;
        let end = offset.checked_add(size).ok_or(ArtError::TileDataTooShort {
            picnum: tile.picnum,
            needed: usize::MAX,
            available: bytes.len(),
        })?;
        if end > bytes.len() {
            return Err(ArtError::TileDataTooShort {
                picnum: tile.picnum,
                needed: end,
                available: bytes.len(),
            });
        }
        let pixels = bytes[offset..end].to_vec();
        offset = end;
        tiles.insert(
            i16::try_from(tile.picnum).expect("validated against MAXUSER_TILES"),
            ArtTile {
                width: tile.width as u16,
                height: tile.height as u16,
                picanm: Picanm::from_disk(tile.picanm_raw),
                pixels,
            },
        );
    }

    Ok(ParsedArt {
        tiles,
        empty_tiles: manifest.empty_tiles,
    })
}

fn parse_manifest(bytes: &[u8]) -> Result<Manifest, ArtError> {
    let short = |needed: usize| ArtError::TooShort {
        needed,
        available: bytes.len(),
    };
    if bytes.len() < 4 {
        return Err(short(4));
    }
    let mut header_start = 0usize;
    let mut version = read_i32(bytes, 0)?;
    // EDuke32 accepts a 8-byte "BUIL"+"DRAT" signature before the version
    // (`artReadHeader` lines 307-315).
    if version == 0x4c49_5542 {
        if bytes.len() < 12 {
            return Err(short(12));
        }
        if read_i32(bytes, 4)? != 0x5452_4144 {
            return Err(ArtError::BadMagic);
        }
        header_start = 8;
        version = read_i32(bytes, header_start)?;
    }
    if version != 1 {
        return Err(ArtError::BadVersion(version));
    }
    let header_end = header_start + ART_V1_HEADER_BYTES;
    if bytes.len() < header_end {
        return Err(short(header_end));
    }
    let _numtiles_ignored = read_i32(bytes, header_start + 4)?;
    let tilestart = read_i32(bytes, header_start + 8)?;
    let tileend = read_i32(bytes, header_start + 12)?;
    if tilestart < 0 || tileend < tilestart || tileend >= MAX_USER_TILES {
        return Err(ArtError::BadTileRange {
            start: tilestart,
            end: tileend,
            max: MAX_USER_TILES,
        });
    }
    let numtiles = (tileend - tilestart + 1) as usize;
    let x_off = header_end;
    let y_off = x_off + numtiles * 2;
    let anm_off = y_off + numtiles * 2;
    let manifest_needed = anm_off + numtiles * 4;
    if bytes.len() < manifest_needed {
        return Err(short(manifest_needed));
    }

    let mut tiles = Vec::new();
    let mut empty_tiles = 0usize;
    for index in 0..numtiles {
        let width = read_i16(bytes, x_off + index * 2)?;
        let height = read_i16(bytes, y_off + index * 2)?;
        let picanm_raw = read_u32(bytes, anm_off + index * 4)?;
        let picnum = tilestart + index as i32;
        if width < 0 || height < 0 {
            return Err(ArtError::NegativeTileSize {
                picnum,
                width,
                height,
            });
        }
        // artReadManifest skips a tile whose width*height is zero.
        if width == 0 || height == 0 {
            empty_tiles += 1;
            continue;
        }
        tiles.push(ManifestTile {
            picnum,
            width,
            height,
            picanm_raw,
        });
    }

    Ok(Manifest {
        tiles,
        empty_tiles,
        data_start: manifest_needed,
    })
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, ArtError> {
    read_array4(bytes, offset).map(i32::from_le_bytes)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ArtError> {
    read_array4(bytes, offset).map(u32::from_le_bytes)
}

fn read_array4(bytes: &[u8], offset: usize) -> Result<[u8; 4], ArtError> {
    let end = offset.checked_add(4).ok_or(ArtError::TooShort {
        needed: usize::MAX,
        available: bytes.len(),
    })?;
    if end > bytes.len() {
        return Err(ArtError::TooShort {
            needed: end,
            available: bytes.len(),
        });
    }
    Ok(bytes[offset..end]
        .try_into()
        .expect("slice is exactly 4 bytes"))
}

fn read_i16(bytes: &[u8], offset: usize) -> Result<i16, ArtError> {
    let end = offset.checked_add(2).ok_or(ArtError::TooShort {
        needed: usize::MAX,
        available: bytes.len(),
    })?;
    if end > bytes.len() {
        return Err(ArtError::TooShort {
            needed: end,
            available: bytes.len(),
        });
    }
    Ok(i16::from_le_bytes(
        bytes[offset..end].try_into().expect("slice is 2 bytes"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art_bytes(tilestart: i32, tiles: &[(i16, i16)]) -> Vec<u8> {
        let tileend = tilestart + tiles.len() as i32 - 1;
        let mut out = Vec::new();
        out.extend_from_slice(&1i32.to_le_bytes());
        out.extend_from_slice(&(tiles.len() as i32).to_le_bytes());
        out.extend_from_slice(&tilestart.to_le_bytes());
        out.extend_from_slice(&tileend.to_le_bytes());
        for &(x, _) in tiles {
            out.extend_from_slice(&x.to_le_bytes());
        }
        for &(_, y) in tiles {
            out.extend_from_slice(&y.to_le_bytes());
        }
        for _ in tiles {
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        out
    }

    fn art_bytes_with_pixels(tilestart: i32, tiles: &[(i16, i16, u32, &[u8])]) -> Vec<u8> {
        let tileend = tilestart + tiles.len() as i32 - 1;
        let mut out = Vec::new();
        out.extend_from_slice(&1i32.to_le_bytes());
        out.extend_from_slice(&(tiles.len() as i32).to_le_bytes());
        out.extend_from_slice(&tilestart.to_le_bytes());
        out.extend_from_slice(&tileend.to_le_bytes());
        for &(x, _, _, _) in tiles {
            out.extend_from_slice(&x.to_le_bytes());
        }
        for &(_, y, _, _) in tiles {
            out.extend_from_slice(&y.to_le_bytes());
        }
        for &(_, _, picanm, _) in tiles {
            out.extend_from_slice(&picanm.to_le_bytes());
        }
        for &(_, _, _, pixels) in tiles {
            out.extend_from_slice(pixels);
        }
        out
    }

    #[test]
    fn parses_heights_and_skips_empty_tiles() {
        let bytes = art_bytes(900, &[(64, 120), (0, 0), (32, 7)]);
        let heights = parse_art_v1(&bytes).expect("valid synthetic ART");
        assert_eq!(heights.len(), 2);
        assert_eq!(heights.get(&900), Some(&120));
        assert_eq!(heights.get(&902), Some(&7));
        assert!(!heights.contains_key(&901));
    }

    #[test]
    fn parses_full_pixel_payloads_and_counts_empty_slots() {
        let raw = [
            0u8, 1, 2, 3, // 2x2 tile: pixels in column-major order
            4, 255, 6, // 3x1 tile: index 255 is transparent
        ];
        let disk = (5u32 << 24) | (1u32 << 16) | (0xFEu32 << 8) | (2u32 << 6) | 3;
        let bytes = art_bytes_with_pixels(
            10,
            &[
                (2, 2, 0, &raw[0..4]),
                (0, 0, 0, &[]),
                (3, 1, disk, &raw[4..7]),
            ],
        );
        let parsed = parse_art_v1_tiles(&bytes).expect("valid synthetic ART");
        assert_eq!(parsed.empty_tiles, 1);
        assert_eq!(parsed.tiles.len(), 2);

        let first = &parsed.tiles[&10];
        assert_eq!((first.width, first.height), (2, 2));
        assert_eq!(first.pixels, vec![0, 1, 2, 3]);
        assert_eq!(first.picanm, Picanm::from_disk(0));

        let second = &parsed.tiles[&12];
        assert_eq!((second.width, second.height), (3, 1));
        assert_eq!(second.pixels, vec![4, 255, 6]);
        assert_eq!(
            second.picanm,
            Picanm {
                num: 3,
                xofs: -2,
                yofs: 1,
                speed: 5,
                anim_type: AnimType::Forward,
            }
        );
        assert!(second.picanm.has_animation_info());
        assert!(!first.picanm.has_animation_info());
    }

    #[test]
    fn parses_anim_type_bits() {
        let disk_type = |value: u32| Picanm::from_disk(value << 6).anim_type;
        assert_eq!(disk_type(0), AnimType::None);
        assert_eq!(disk_type(1), AnimType::Oscillate);
        assert_eq!(disk_type(2), AnimType::Forward);
        assert_eq!(disk_type(3), AnimType::Backward);
    }

    #[test]
    fn rejects_truncated_pixel_payload() {
        let bytes = art_bytes_with_pixels(20, &[(2, 2, 0, &[1, 2, 3])]);
        assert_eq!(
            parse_art_v1_tiles(&bytes),
            Err(ArtError::TileDataTooShort {
                picnum: 20,
                needed: 28,
                available: 27,
            })
        );
        // The header-only parser still reads the manifest without pixels.
        let header_only = art_bytes(20, &[(2, 2)]);
        assert_eq!(parse_art_v1(&header_only).unwrap().get(&20), Some(&2));
    }

    #[test]
    fn accepts_the_buildrat_signature_prefix() {
        let plain = art_bytes(10, &[(16, 24)]);
        let mut wrapped = Vec::new();
        wrapped.extend_from_slice(&0x4c49_5542i32.to_le_bytes()); // BUIL
        wrapped.extend_from_slice(&0x5452_4144i32.to_le_bytes()); // DRAT
        wrapped.extend_from_slice(&plain);
        assert_eq!(parse_art_v1(&wrapped).unwrap().get(&10), Some(&24));
    }

    #[test]
    fn rejects_bad_version_range_and_truncation() {
        let mut wrong = art_bytes(0, &[(16, 16)]);
        wrong[0..4].copy_from_slice(&2i32.to_le_bytes());
        assert_eq!(parse_art_v1(&wrong), Err(ArtError::BadVersion(2)));

        let bad_range = art_bytes(MAX_USER_TILES - 1, &[(16, 16), (16, 16)]);
        assert!(matches!(
            parse_art_v1(&bad_range),
            Err(ArtError::BadTileRange { .. })
        ));

        let bytes = art_bytes(0, &[(16, 16)]);
        assert!(matches!(
            parse_art_v1(&bytes[..bytes.len() - 1]),
            Err(ArtError::TooShort { .. })
        ));

        let mut negative = art_bytes(5, &[(-1, 10)]);
        // Patch width to -1 via the helper already writing x; check the error.
        assert!(matches!(
            parse_art_v1(&negative),
            Err(ArtError::NegativeTileSize { picnum: 5, .. })
        ));
        negative.clear();
        assert!(matches!(
            parse_art_v1(&negative),
            Err(ArtError::TooShort { .. })
        ));
    }
}
