//! Minimal Build ART version 1 header parser (pure, no I/O).
//!
//! The generator never reads game assets at generation time. `init-catalog
//! --art` uses this parser on user-supplied `TILES*.ART` files to harvest each
//! tile's `tilesiz[picnum].y` into `decor.toml`'s optional `tile_height`.
//!
//! Verified format (`vendor-ref/eduke32/source/build/src/tiles.cpp`
//! `artReadHeader` / `artReadManifest`, and `source/build/doc/buildinf.txt`
//! lines 25-68):
//!
//! ```text
//! i32 artversion = 1        (optionally preceded by "BUIL" "DRAT" magic)
//! i32 numtiles              (ignored by EDuke32's loader)
//! i32 localtilestart
//! i32 localtileend
//! i16 tilesizx[numtiles]
//! i16 tilesizy[numtiles]
//! u32 picanm[numtiles]
//! pixel data...
//! ```
//!
//! All integers are little-endian. The tile range is checked against
//! `MAXUSERTILES` (`MAXTILES - 256`, `build.h` line 95). Tiles with a zero
//! width or height are empty slots and are skipped, matching `artReadManifest`.
//! Pixel payload is not read: we only need the header/manifest arrays.

use std::collections::BTreeMap;

use crate::mapfile::MAX_TILES;

/// `MAXUSERTILES` in `source/build/include/build.h` line 95.
pub const MAX_USER_TILES: i32 = MAX_TILES - 256;

/// Size of the fixed header after the optional `BUILDRAT` magic, in bytes.
pub const ART_V1_HEADER_BYTES: usize = 16;

/// Why a byte slice is not a readable Build ART v1 header.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ArtError {
    #[error("ART data is too short: needed at least {needed} bytes, got {available}")]
    TooShort { needed: usize, available: usize },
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

/// Parse the ART v1 header and manifest, returning each non-empty tile's
/// height in pixels keyed by picnum. The pixel payload is ignored.
pub fn parse_art_v1(bytes: &[u8]) -> Result<BTreeMap<i16, u16>, ArtError> {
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
    let x_bytes = numtiles * 2;
    let y_bytes = numtiles * 2;
    let picanm_bytes = numtiles * 4;
    let manifest_needed = header_end + x_bytes + y_bytes + picanm_bytes;
    if bytes.len() < manifest_needed {
        return Err(short(manifest_needed));
    }
    let x_off = header_end;
    let y_off = x_off + x_bytes;
    let mut heights = BTreeMap::new();
    for index in 0..numtiles {
        let width = read_i16(bytes, x_off + index * 2)?;
        let height = read_i16(bytes, y_off + index * 2)?;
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
            continue;
        }
        heights.insert(
            i16::try_from(picnum).expect("validated against MAXUSER_TILES"),
            height as u16,
        );
    }
    Ok(heights)
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, ArtError> {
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
    Ok(i32::from_le_bytes(
        bytes[offset..end].try_into().expect("slice is 4 bytes"),
    ))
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
