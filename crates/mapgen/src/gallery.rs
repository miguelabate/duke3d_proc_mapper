//! Pure helpers for `tile-gallery`: palette decoding, ART pixel decoding,
//! deterministic PNG/base64 encoding, catalog-usage parsing, and self-contained
//! HTML rendering.
//!
//! No I/O happens here. The CLI reads user-supplied GRP/ART/PALETTE/catalog
//! files and passes bytes/text in; nothing in this module writes files or reads
//! game data. The generated HTML embeds decoded tile art, so it is for local
//! use only and is never committed or redistributed.
//!
//! Engine facts used here (sources in `docs/verify.md`):
//! - `PALETTE.DAT` starts with 768 bytes of 6-bit RGB DAC values, R then G then
//!   B (`buildinf.txt` lines 110-124; `palette.cpp` lines 161-165, 695-697).
//!   EDuke32 scales each byte with `k <<= 2`, i.e. `v * 4`
//!   (`palette.cpp:164-165`).
//! - ART pixels are palette indices in column-major order and index 255 is
//!   transparent (`tiles.cpp` lines 811-833; `buildinf.txt` lines 94-106).
//! - `picanm` animation fields are decoded by `tileConvertAnimFormat`
//!   (`tiles.cpp:385-394`; `build.h:939-968`).
//! - Catalog fields use the exact names documented in
//!   `docs/catalog-schema.md`: `wall_tiles`, `floor_tiles`, `ceiling_tiles`,
//!   `door_tile`, and sprite entries refer to tiles by `name`.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::art::ArtTile;
use crate::catalog::{CatalogText, NameTable};
use crate::mapfile::MAX_TILES;

/// First 768 bytes of `PALETTE.DAT` are the 6-bit RGB main palette.
pub const PALETTE_RGB_BYTES: usize = 768;

/// Build treats palette index 255 as the transparent/masked color.
pub const TRANSPARENT_INDEX: u8 = 255;

/// Why a byte slice is not a readable `PALETTE.DAT` palette.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PaletteError {
    #[error(
        "PALETTE.DAT is too short: needed the first {PALETTE_RGB_BYTES} bytes, got {available}"
    )]
    TooShort { available: usize },
}

/// Decoded 8-bit RGB palette (256 entries), scaled from the 6-bit file values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    rgb: [[u8; 3]; 256],
}

impl Palette {
    /// Read the main palette from the first 768 bytes of `PALETTE.DAT`.
    ///
    /// EDuke32's `paletteLoadFromDisk` reads 768 bytes and performs
    /// `for (unsigned char & k : palette) k <<= 2;` (`palette.cpp:161-165`).
    /// We do the same 8-bit truncating multiply by four. Low two bits of each
    /// 6-bit component stay zero, matching the engine rather than rounding or
    /// replicating high bits with `(v << 2) | (v >> 4)`.
    pub fn parse(bytes: &[u8]) -> Result<Self, PaletteError> {
        if bytes.len() < PALETTE_RGB_BYTES {
            return Err(PaletteError::TooShort {
                available: bytes.len(),
            });
        }
        let mut rgb = [[0u8; 3]; 256];
        for (index, entry) in rgb.iter_mut().enumerate() {
            for (channel, value) in entry.iter_mut().enumerate() {
                let raw = bytes[index * 3 + channel];
                *value = Self::scale_component(raw);
            }
        }
        Ok(Self { rgb })
    }

    /// Scale one 6-bit palette byte exactly as EDuke32 does (`unsigned char
    /// k <<= 2`): multiply by four in 8-bit arithmetic.
    pub fn scale_component(value: u8) -> u8 {
        value.wrapping_mul(4)
    }

    /// Scaled 8-bit RGB for palette index `index`.
    pub fn rgb(&self, index: u8) -> [u8; 3] {
        self.rgb[index as usize]
    }
}

/// Why a tile's indexed pixels could not be decoded to RGBA.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TileDecodeError {
    #[error("tile pixel payload length {actual} does not match {width}x{height} ({expected})")]
    PixelLength {
        width: u16,
        height: u16,
        expected: usize,
        actual: usize,
    },
    #[error("tile {width}x{height} is too large to decode to RGBA")]
    TooLarge { width: u16, height: u16 },
}

/// Decode one ART tile's column-major palette indices into row-major RGBA.
///
/// The ART byte for screen pixel `(x, y)` is `tile.pixels[x * height + y]`
/// (`buildinf.txt` lines 94-106; `tiles.cpp` `artConvertRGB` line 819).
/// Palette index 255 becomes `[0, 0, 0, 0]` (transparent); every other index
/// becomes its scaled RGB with alpha 255 (`tiles.cpp` lines 821-830).
pub fn decode_tile_rgba(tile: &ArtTile, palette: &Palette) -> Result<Vec<u8>, TileDecodeError> {
    let width = usize::from(tile.width);
    let height = usize::from(tile.height);
    let expected = width * height;
    if tile.pixels.len() != expected {
        return Err(TileDecodeError::PixelLength {
            width: tile.width,
            height: tile.height,
            expected,
            actual: tile.pixels.len(),
        });
    }
    let rgba_len = expected.checked_mul(4).ok_or(TileDecodeError::TooLarge {
        width: tile.width,
        height: tile.height,
    })?;
    let mut rgba = vec![0u8; rgba_len];
    for y in 0..height {
        for x in 0..width {
            let palette_index = tile.pixels[x * height + y];
            if palette_index == TRANSPARENT_INDEX {
                // Masked pixels stay all-zero RGBA (alpha 0); their RGB is
                // never shown and should not leak a palette color.
                continue;
            }
            let [r, g, b] = palette.rgb(palette_index);
            let out = (y * width + x) * 4;
            rgba[out] = r;
            rgba[out + 1] = g;
            rgba[out + 2] = b;
            rgba[out + 3] = 255;
        }
    }
    Ok(rgba)
}

/// Why an RGBA buffer could not be encoded as PNG.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PngError {
    #[error("RGBA buffer length {actual} does not match {width}x{height}x4 ({expected})")]
    LengthMismatch {
        width: u32,
        height: u32,
        expected: usize,
        actual: usize,
    },
    #[error("image is too large to encode as a PNG")]
    TooLarge,
}

/// Encode a row-major 8-bit RGBA image as a deterministic PNG file.
///
/// This is a tiny pure-Rust encoder with no compression library dependency:
/// the zlib stream uses one DEFLATE block with fixed Huffman codes and a
/// compact greedy LZ77 match finder (see [`zlib_compress`]). Output is
/// byte-identical for the same input and avoids adding a dependency to the MIT
/// project. The PNG is always color type 6 (RGBA), bit depth 8, filter type 0
/// on every scanline.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, PngError> {
    let width_usize = usize::try_from(width).map_err(|_| PngError::TooLarge)?;
    let height_usize = usize::try_from(height).map_err(|_| PngError::TooLarge)?;
    let expected = width_usize
        .checked_mul(height_usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(PngError::TooLarge)?;
    if rgba.len() != expected {
        return Err(PngError::LengthMismatch {
            width,
            height,
            expected,
            actual: rgba.len(),
        });
    }

    let row_bytes = width_usize.checked_mul(4).ok_or(PngError::TooLarge)?;
    let raw_len = row_bytes
        .checked_add(1)
        .and_then(|stride| stride.checked_mul(height_usize))
        .ok_or(PngError::TooLarge)?;
    let mut raw = Vec::with_capacity(raw_len);
    for row in 0..height_usize {
        // Filter type 0 (None) followed by one RGBA scanline.
        raw.push(0);
        let start = row * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    let zlib = zlib_compress(&raw);
    let mut out = Vec::new();
    out.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type: truecolor with alpha (RGBA)
    ihdr[10] = 0; // compression method: deflate
    ihdr[11] = 0; // filter method: adaptive
    ihdr[12] = 0; // interlace: none
    write_png_chunk(&mut out, b"IHDR", &ihdr)?;
    write_png_chunk(&mut out, b"IDAT", &zlib)?;
    write_png_chunk(&mut out, b"IEND", &[])?;
    Ok(out)
}

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Standard base64 alphabet, no line breaks, `=` padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[usize::from(b0 >> 2)] as char);
        out.push(TABLE[usize::from(((b0 & 0x03) << 4) | (b1 >> 4))] as char);
        if chunk.len() > 1 {
            out.push(TABLE[usize::from(((b1 & 0x0F) << 2) | (b2 >> 6))] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[usize::from(b2 & 0x3F)] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Result<(), PngError> {
    let length = u32::try_from(data.len()).map_err(|_| PngError::TooLarge)?;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc32(kind, data).to_be_bytes());
    Ok(())
}

/// A zlib stream containing one DEFLATE block with fixed Huffman codes and a
/// simple greedy LZ77 match finder. Pixel art is highly repetitive (alpha
/// bytes, transparent zeros, repeated palette colors), so even this compact
/// compressor keeps a multi-thousand-tile HTML far smaller than stored blocks
/// while adding no dependency to the project.
fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 + 64);
    // CMF=0x78 (deflate, 32K window); FLG=0x01 makes (CMF<<8|FLG) % 31 == 0.
    out.push(0x78);
    out.push(0x01);
    let mut writer = BitWriter::new();
    writer.write_bits(1, 1); // BFINAL = 1: this is the final block
    writer.write_bits(1, 2); // BTYPE = 01: fixed Huffman codes
    compress_fixed_block(&mut writer, data);
    writer.write_fixed_symbol(256); // end-of-block symbol
    writer.finish();
    out.extend_from_slice(&writer.bytes);
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Bit writer for DEFLATE's LSB-first bit packing.
struct BitWriter {
    bytes: Vec<u8>,
    accumulator: u64,
    bit_count: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            accumulator: 0,
            bit_count: 0,
        }
    }

    /// Write the low `count` bits of `value`, least-significant bit first
    /// (used for DEFLATE header flags and extra bits).
    fn write_bits(&mut self, value: u32, count: u32) {
        if count == 0 {
            return;
        }
        debug_assert!(count <= 32);
        let mask = if count == 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        self.accumulator |= u64::from(value & mask) << self.bit_count;
        self.bit_count += count;
        while self.bit_count >= 8 {
            self.bytes.push((self.accumulator & 0xFF) as u8);
            self.accumulator >>= 8;
            self.bit_count -= 8;
        }
    }

    /// Write a canonical Huffman code (defined most-significant bit first in
    /// RFC 1951) into DEFLATE's LSB-first bit stream.
    fn write_huffman_code(&mut self, code: u32, length: u32) {
        let reversed = code.reverse_bits() >> (32 - length);
        self.write_bits(reversed, length);
    }

    /// Write a fixed-Huffman literal/length symbol (RFC 1951 section 3.2.6).
    fn write_fixed_symbol(&mut self, symbol: u16) {
        match symbol {
            0..=143 => self.write_huffman_code(0x30 + u32::from(symbol), 8),
            144..=255 => self.write_huffman_code(0x190 + u32::from(symbol) - 144, 9),
            256..=279 => self.write_huffman_code(u32::from(symbol) - 256, 7),
            280..=287 => self.write_huffman_code(0xC0 + u32::from(symbol) - 280, 8),
            _ => unreachable!("fixed Huffman symbol out of range"),
        }
    }

    fn write_length(&mut self, length: usize) {
        let (symbol, extra_bits, extra_value) = length_code(length);
        self.write_fixed_symbol(symbol);
        if extra_bits > 0 {
            self.write_bits(u32::from(extra_value), u32::from(extra_bits));
        }
    }

    fn write_distance(&mut self, distance: usize) {
        let (code, extra_bits, extra_value) = distance_code(distance);
        // Fixed distance codes are the 5-bit representations of 0..=29.
        self.write_huffman_code(u32::from(code), 5);
        if extra_bits > 0 {
            self.write_bits(u32::from(extra_value), u32::from(extra_bits));
        }
    }

    /// Flush remaining partial-byte bits zero-padded, as zlib expects.
    fn finish(&mut self) {
        if self.bit_count > 0 {
            self.bytes.push((self.accumulator & 0xFF) as u8);
            self.accumulator = 0;
            self.bit_count = 0;
        }
    }
}

const WINDOW_SIZE: usize = 32_768;
const WINDOW_MASK: usize = WINDOW_SIZE - 1;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const MAX_CHAIN: usize = 8;
const HASH_BITS: u32 = 14;
const HASH_SIZE: usize = 1 << HASH_BITS;
const HASH_MASK: usize = HASH_SIZE - 1;

/// RFC 1951 length codes 257..=285: base lengths and extra-bit counts.
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

/// RFC 1951 distance codes 0..=29: base distances and extra-bit counts.
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn length_code(length: usize) -> (u16, u8, u16) {
    for index in (0..LENGTH_BASE.len()).rev() {
        let base = usize::from(LENGTH_BASE[index]);
        if length >= base {
            let extra_bits = LENGTH_EXTRA[index];
            return (257 + index as u16, extra_bits, (length - base) as u16);
        }
    }
    unreachable!("DEFLATE match length is at least 3")
}

fn distance_code(distance: usize) -> (u8, u8, u16) {
    for index in (0..DISTANCE_BASE.len()).rev() {
        let base = usize::from(DISTANCE_BASE[index]);
        if distance >= base {
            let extra_bits = DISTANCE_EXTRA[index];
            return (index as u8, extra_bits, (distance - base) as u16);
        }
    }
    unreachable!("DEFLATE match distance is at least 1")
}

fn hash3(data: &[u8], position: usize) -> usize {
    let value = (u32::from(data[position]) << 16)
        | (u32::from(data[position + 1]) << 8)
        | u32::from(data[position + 2]);
    (value.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize & HASH_MASK
}

fn compress_fixed_block(writer: &mut BitWriter, data: &[u8]) {
    // `head` maps a 3-byte hash to position + 1 (0 = empty). `previous` is a
    // ring buffer of older positions with the same hash, bounded to the 32K
    // DEFLATE window; 8 candidates is plenty for pixel-art runs and keeps the
    // encoder linear and fast.
    let mut head = vec![0usize; HASH_SIZE];
    let mut previous = vec![0usize; WINDOW_SIZE];
    let mut position = 0usize;

    while position < data.len() {
        let mut best_length = 0usize;
        let mut best_distance = 0usize;

        if position + MIN_MATCH <= data.len() {
            let hash = hash3(data, position);
            let max_length = (data.len() - position).min(MAX_MATCH);
            let mut candidate_plus = head[hash];
            let mut steps = 0usize;
            while candidate_plus != 0 && steps < MAX_CHAIN {
                let candidate = candidate_plus - 1;
                if candidate >= position || position - candidate > WINDOW_SIZE {
                    break;
                }
                if best_length < max_length
                    && data[candidate + best_length] == data[position + best_length]
                {
                    let mut length = 0usize;
                    while length < max_length && data[candidate + length] == data[position + length]
                    {
                        length += 1;
                    }
                    if length > best_length {
                        best_length = length;
                        best_distance = position - candidate;
                        if length == max_length {
                            break;
                        }
                    }
                }
                let next_plus = previous[candidate & WINDOW_MASK];
                if next_plus == 0 {
                    break;
                }
                let next = next_plus - 1;
                if next >= candidate {
                    break;
                }
                candidate_plus = next_plus;
                steps += 1;
            }

            // Insert this position after searching so a distance of exactly
            // WINDOW_SIZE still sees its old chain entry.
            previous[position & WINDOW_MASK] = head[hash];
            head[hash] = position + 1;

            if best_length >= MIN_MATCH {
                writer.write_length(best_length);
                writer.write_distance(best_distance);
                let end = position + best_length;
                // Index skipped positions too so later matches can find them.
                for skipped in position + 1..end {
                    if skipped + MIN_MATCH <= data.len() {
                        let skipped_hash = hash3(data, skipped);
                        previous[skipped & WINDOW_MASK] = head[skipped_hash];
                        head[skipped_hash] = skipped + 1;
                    }
                }
                position = end;
                continue;
            }
        }

        writer.write_fixed_symbol(u16::from(data[position]));
        position += 1;
    }
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

const fn make_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = make_crc32_table();

fn png_crc32(kind: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in kind.iter().chain(data.iter()) {
        let index = ((crc ^ u32::from(byte)) & 0xFF) as usize;
        crc = CRC32_TABLE[index] ^ (crc >> 8);
    }
    !crc
}

/// Inclusive picnum range plus minimum tile size filter for the gallery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileFilter {
    /// Inclusive `(start, end)` picnum range; `None` keeps everything.
    pub range: Option<(i32, i32)>,
    /// Skip tiles whose width or height is below this many pixels.
    pub min_size: u16,
}

impl TileFilter {
    /// Whether a tile passes `--range` (inclusive) and `--min-size` (both
    /// width and height must be at least `min_size`).
    pub fn accepts(&self, picnum: i32, width: u16, height: u16) -> bool {
        let in_range = self
            .range
            .is_none_or(|(start, end)| picnum >= start && picnum <= end);
        in_range && width >= self.min_size && height >= self.min_size
    }
}

/// Text of the optional catalog files used to mark tiles. `path` is a label
/// for errors/labels (the CLI passes the file name, e.g. `themes.toml`).
#[derive(Clone, Copy, Debug, Default)]
pub struct CatalogUsageFiles<'a> {
    pub themes: Option<CatalogText<'a>>,
    pub decor: Option<CatalogText<'a>>,
    pub enemies: Option<CatalogText<'a>>,
    pub pickups: Option<CatalogText<'a>>,
}

/// Why a catalog file could not be scanned for gallery usage marks.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CatalogUsageError {
    #[error("{path}: invalid TOML: {message}")]
    InvalidToml { path: String, message: String },
    #[error("{path}: picnum {picnum} is outside 0..{max}")]
    PicnumOutOfRange { path: String, picnum: i64, max: i32 },
}

/// Catalog usage collected from `themes.toml`, `decor.toml`, `enemies.toml`,
/// and `pickups.toml`, keyed by picnum. Labels are deterministic and list the
/// file plus the theme/field or sprite name that references the tile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogUsage {
    uses: BTreeMap<i16, Vec<String>>,
    warnings: Vec<String>,
}

impl CatalogUsage {
    /// Labels for `picnum`, or an empty slice when unused.
    pub fn uses_for(&self, picnum: i16) -> &[String] {
        self.uses.get(&picnum).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Unresolvable sprite names or missing names tables. The CLI prints these
    /// as warnings on stderr; they never silently invent a picnum.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
}

/// Parse the optional catalog files and collect which picnums each reference
/// uses. Theme tiles use raw `picnum` fields; decor/enemy/pickup rows resolve
/// their `name` through `names`, matching `docs/catalog-schema.md`.
///
/// This scan is lenient about draft/incomplete catalogs: placeholders and
/// files that are absent are skipped, unknown extra fields are ignored, and
/// invalid TOML is still an error naming the file.
pub fn collect_catalog_usage(
    files: &CatalogUsageFiles<'_>,
    names: Option<&NameTable>,
) -> Result<CatalogUsage, CatalogUsageError> {
    let mut usage = CatalogUsage::default();

    if let Some(themes) = files.themes {
        let doc: ThemesDoc = parse_toml(themes)?;
        for theme in doc.themes {
            let theme_name = if theme.name.is_empty() {
                "(unnamed)"
            } else {
                theme.name.as_str()
            };
            add_surface_usage(
                &mut usage,
                themes.path,
                &format!("theme `{theme_name}`"),
                "wall_tiles",
                &theme.wall_tiles,
            )?;
            add_surface_usage(
                &mut usage,
                themes.path,
                &format!("theme `{theme_name}`"),
                "floor_tiles",
                &theme.floor_tiles,
            )?;
            add_surface_usage(
                &mut usage,
                themes.path,
                &format!("theme `{theme_name}`"),
                "ceiling_tiles",
                &theme.ceiling_tiles,
            )?;
            if let Some(door) = theme.door_tile {
                if let Some(picnum) = door.picnum {
                    let label = format!("{}: theme `{theme_name}` door_tile", themes.path);
                    add_picnum(&mut usage, themes.path, picnum, label)?;
                }
            }
        }
    }

    if let Some(decor) = files.decor {
        let doc: DecorDoc = parse_toml(decor)?;
        for row in doc.rows {
            let Some(name) = nonempty(row.name) else {
                usage
                    .warnings
                    .push(format!("{}: decor row without a name; skipped", decor.path));
                continue;
            };
            let label = match nonempty(row.group) {
                Some(group) => format!("{}: decor `{name}` (group `{group}`)", decor.path),
                None => format!("{}: decor `{name}`", decor.path),
            };
            add_named_usage(&mut usage, decor.path, names, &name, label);
        }
    }

    if let Some(enemies) = files.enemies {
        let doc: EnemiesDoc = parse_toml(enemies)?;
        for row in doc.rows {
            let Some(name) = nonempty(row.name) else {
                usage.warnings.push(format!(
                    "{}: enemy row without a name; skipped",
                    enemies.path
                ));
                continue;
            };
            let label = format!("{}: enemy `{name}`", enemies.path);
            add_named_usage(&mut usage, enemies.path, names, &name, label);
        }
    }

    if let Some(pickups) = files.pickups {
        let doc: PickupsDoc = parse_toml(pickups)?;
        for row in doc.rows {
            let Some(name) = nonempty(row.name) else {
                usage.warnings.push(format!(
                    "{}: pickup row without a name; skipped",
                    pickups.path
                ));
                continue;
            };
            let label = match nonempty(row.kind) {
                Some(kind) => format!("{}: pickup `{name}` ({kind})", pickups.path),
                None => format!("{}: pickup `{name}`", pickups.path),
            };
            add_named_usage(&mut usage, pickups.path, names, &name, label);
        }
    }

    Ok(usage)
}

fn add_surface_usage(
    usage: &mut CatalogUsage,
    path: &str,
    theme_label: &str,
    field: &str,
    tiles: &[TileDoc],
) -> Result<(), CatalogUsageError> {
    for (index, tile) in tiles.iter().enumerate() {
        if let Some(picnum) = tile.picnum {
            let label = format!("{path}: {theme_label} {field}[{index}]");
            add_picnum(usage, path, picnum, label)?;
        }
    }
    Ok(())
}

fn add_named_usage(
    usage: &mut CatalogUsage,
    path: &str,
    names: Option<&NameTable>,
    name: &str,
    label: String,
) {
    let Some(names) = names else {
        usage.warnings.push(format!(
            "{path}: no name table is available to resolve `{name}`; pass --names-h or provide names.resolved.toml"
        ));
        return;
    };
    let Some(resolved) = names.get(name) else {
        usage.warnings.push(format!(
            "{path}: name `{name}` is not in the name table; skipped"
        ));
        return;
    };
    // MAXTILES (30720) fits an i16, so resolved names are valid ART keys.
    let picnum = resolved.picnum.get();
    let list = usage.uses.entry(picnum).or_default();
    if !list.iter().any(|existing| existing == &label) {
        list.push(label);
    }
}

fn add_picnum(
    usage: &mut CatalogUsage,
    path: &str,
    picnum: i64,
    label: String,
) -> Result<(), CatalogUsageError> {
    let max = MAX_TILES - 1;
    if !(0..=i64::from(max)).contains(&picnum) {
        return Err(CatalogUsageError::PicnumOutOfRange {
            path: path.to_string(),
            picnum,
            max,
        });
    }
    let picnum = i16::try_from(picnum).expect("MAX_TILES - 1 fits i16");
    let list = usage.uses.entry(picnum).or_default();
    if !list.iter().any(|existing| existing == &label) {
        list.push(label);
    }
    Ok(())
}

fn parse_toml<T: for<'de> Deserialize<'de>>(text: CatalogText<'_>) -> Result<T, CatalogUsageError> {
    toml::from_str(text.text).map_err(|err| CatalogUsageError::InvalidToml {
        path: text.path.to_string(),
        message: err.to_string(),
    })
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

#[derive(Deserialize)]
struct ThemesDoc {
    #[serde(default, rename = "theme")]
    themes: Vec<ThemeDoc>,
}

#[derive(Deserialize)]
struct ThemeDoc {
    #[serde(default)]
    name: String,
    #[serde(default)]
    wall_tiles: Vec<TileDoc>,
    #[serde(default)]
    floor_tiles: Vec<TileDoc>,
    #[serde(default)]
    ceiling_tiles: Vec<TileDoc>,
    #[serde(default)]
    door_tile: Option<TileDoc>,
}

#[derive(Deserialize)]
struct TileDoc {
    #[serde(default)]
    picnum: Option<i64>,
}

#[derive(Deserialize)]
struct DecorDoc {
    #[serde(default, rename = "decor")]
    rows: Vec<NamedDoc>,
}

#[derive(Deserialize)]
struct EnemiesDoc {
    #[serde(default, rename = "enemy")]
    rows: Vec<NamedDoc>,
}

#[derive(Deserialize)]
struct PickupsDoc {
    #[serde(default, rename = "pickup")]
    rows: Vec<NamedDoc>,
}

#[derive(Deserialize)]
struct NamedDoc {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

/// One tile to include in the rendered gallery, plus its labels.
#[derive(Clone, Copy, Debug)]
pub struct GalleryTileView<'a> {
    pub picnum: i16,
    pub names: &'a [String],
    pub tile: &'a ArtTile,
    pub catalog_uses: &'a [String],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GalleryRenderOptions {
    /// Whether `--catalog` was supplied. Shows the "catalog tiles only" filter
    /// and catalog-usage badges when true.
    pub catalog_enabled: bool,
}

/// Why HTML rendering failed (only possible from a malformed tile buffer).
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GalleryError {
    #[error(transparent)]
    Decode(#[from] TileDecodeError),
    #[error(transparent)]
    Png(#[from] PngError),
}

/// Escape text for HTML element content and double-quoted attributes.
/// Names come from user files, so every dynamic string goes through this.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Render one self-contained HTML gallery with inline CSS/JS and PNG data
/// URIs. Deterministic: the same slice order, names, tiles, and catalog uses
/// produce byte-identical HTML. `tiles` should already be sorted by the caller
/// (the CLI passes them in ascending picnum order).
pub fn render_gallery_html(
    tiles: &[GalleryTileView<'_>],
    palette: &Palette,
    options: GalleryRenderOptions,
) -> Result<String, GalleryError> {
    let mut html = String::new();
    html.push_str(HTML_HEAD);
    if options.catalog_enabled {
        html.push_str(
            "<p class=\"howto-note\">Tiles marked <span class=\"badge\">catalog</span> are referenced by the catalog passed to <code>tile-gallery</code>; each card lists the file and entry.</p>\n",
        );
    }
    html.push_str(
        "<div class=\"controls\">\n\
<label>Search <input id=\"search\" type=\"search\" placeholder=\"picnum or name (e.g. 626 or BRICK)\" autocomplete=\"off\"></label>\n\
<label><input id=\"named-only\" type=\"checkbox\"> Named tiles only</label>\n",
    );
    if options.catalog_enabled {
        html.push_str(
            "<label><input id=\"catalog-only\" type=\"checkbox\"> Catalog tiles only</label>\n",
        );
    }
    html.push_str(
        "<span id=\"visible-count\" class=\"count\"></span>\n</div>\n</header>\n<main class=\"grid\" id=\"gallery\">\n",
    );

    for view in tiles {
        let rgba = decode_tile_rgba(view.tile, palette)?;
        let png = encode_png_rgba(
            u32::from(view.tile.width),
            u32::from(view.tile.height),
            &rgba,
        )?;
        let data_uri = format!("data:image/png;base64,{}", base64_encode(&png));

        let display_name = if view.names.is_empty() {
            "unnamed".to_string()
        } else {
            view.names.join(", ")
        };
        let search_text =
            format!("{} #{} {}", view.picnum, view.picnum, view.names.join(" ")).to_lowercase();
        let named = !view.names.is_empty();
        let catalog_used = options.catalog_enabled && !view.catalog_uses.is_empty();
        let alt = if view.names.is_empty() {
            format!("Tile {}", view.picnum)
        } else {
            format!("Tile {} {}", view.picnum, view.names.join(", "))
        };

        html.push_str("<article class=\"card\" tabindex=\"0\" role=\"button\"");
        html.push_str(&format!(
            " data-picnum=\"{}\" data-search=\"{}\" data-named=\"{}\" data-catalog=\"{}\"",
            view.picnum,
            escape_html(&search_text),
            if named { 1 } else { 0 },
            if catalog_used { 1 } else { 0 },
        ));
        html.push_str(&format!(
            " title=\"Click to copy picnum {}\" aria-label=\"Tile {}: {} (click to copy picnum)\">\n",
            view.picnum,
            view.picnum,
            escape_html(&display_name),
        ));

        html.push_str("<div class=\"thumb\"><img src=\"");
        html.push_str(&data_uri);
        html.push_str(&format!(
            "\" alt=\"{}\" width=\"{}\" height=\"{}\" loading=\"lazy\" decoding=\"async\"></div>\n",
            escape_html(&alt),
            view.tile.width,
            view.tile.height,
        ));

        html.push_str("<div class=\"meta\">\n");
        html.push_str(&format!(
            "<div class=\"pic\">#{}<span class=\"hint\">click to copy</span></div>\n",
            view.picnum
        ));
        if named {
            html.push_str(&format!(
                "<div class=\"name\">{}</div>\n",
                escape_html(&display_name)
            ));
        } else {
            html.push_str("<div class=\"name unnamed\">(no name)</div>\n");
        }
        html.push_str(&format!(
            "<div class=\"size\">{} &times; {} px</div>\n",
            view.tile.width, view.tile.height
        ));
        if view.tile.picanm.has_animation_info() {
            let frames = u16::from(view.tile.picanm.num) + 1;
            let type_label = view.tile.picanm.anim_type;
            html.push_str(&format!(
                "<div class=\"anim\">anim: {} frame{}, {}, speed {}</div>\n",
                frames,
                if frames == 1 { "" } else { "s" },
                type_label,
                view.tile.picanm.speed
            ));
        }
        if catalog_used {
            html.push_str("<div class=\"usage\"><span class=\"badge\">catalog</span><ul>");
            for usage in view.catalog_uses {
                html.push_str(&format!("<li>{}</li>", escape_html(usage)));
            }
            html.push_str("</ul></div>\n");
        }
        html.push_str("</div>\n</article>\n");
    }

    html.push_str("</main>\n");
    html.push_str(
        "<div id=\"toast\" class=\"toast\" role=\"status\" aria-live=\"polite\"></div>\n",
    );
    html.push_str(HTML_SCRIPT);
    Ok(html)
}

const HTML_HEAD: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Tile gallery</title>
<style>
:root { color-scheme: dark; }
* { box-sizing: border-box; }
body { margin: 0; font-family: system-ui, -apple-system, "Segoe UI", sans-serif; background: #14161a; color: #e6e8ec; }
.header { padding: 1rem 1.25rem 0.5rem; max-width: 1400px; margin: 0 auto; }
h1 { margin: 0 0 0.4rem; font-size: 1.4rem; }
.warning { margin: 0.4rem 0; padding: 0.5rem 0.75rem; border: 1px solid #7a5b1e; background: #2b2414; border-radius: 6px; font-size: 0.9rem; }
.howto { font-size: 0.9rem; line-height: 1.45; }
.howto h2 { font-size: 1rem; margin: 0.75rem 0 0.25rem; }
.howto pre { margin: 0.4rem 0; padding: 0.6rem 0.75rem; background: #1d2026; border-radius: 6px; overflow-x: auto; }
.howto code { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
.howto-note { font-size: 0.85rem; color: #b8bdc7; }
.controls { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem 1.25rem; padding: 0.75rem 0 0.25rem; font-size: 0.9rem; }
.controls input[type="search"] { padding: 0.4rem 0.55rem; border-radius: 6px; border: 1px solid #3a3f48; background: #1d2026; color: inherit; min-width: 16rem; }
.count { color: #aeb4bf; margin-left: auto; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: 0.75rem; padding: 0.75rem 1.25rem 2rem; max-width: 1400px; margin: 0 auto; }
.card { background: #1d2026; border: 1px solid #30353e; border-radius: 8px; padding: 0.6rem; cursor: pointer; outline: none; display: flex; flex-direction: column; gap: 0.5rem; }
.card:hover, .card:focus-visible { border-color: #6aa9ff; }
.thumb { min-height: 84px; display: flex; align-items: center; justify-content: center; border-radius: 5px; padding: 0.35rem; background: repeating-conic-gradient(#22262d 0% 25%, #2c313a 0% 50%) 50% / 16px 16px; }
.thumb img { image-rendering: pixelated; max-width: 100%; max-height: 180px; width: auto; height: auto; display: block; }
.meta { font-size: 0.82rem; line-height: 1.35; min-width: 0; }
.pic { font-weight: 700; font-size: 0.95rem; }
.hint { margin-left: 0.4rem; font-weight: 400; font-size: 0.7rem; color: #8f96a3; text-transform: uppercase; letter-spacing: 0.03em; }
.name { color: #d7e4ff; overflow-wrap: anywhere; }
.name.unnamed { color: #8f96a3; font-style: italic; }
.size, .anim { color: #aeb4bf; }
.usage { margin-top: 0.35rem; padding-top: 0.35rem; border-top: 1px solid #30353e; color: #c8cdd6; }
.usage ul { margin: 0.25rem 0 0; padding-left: 1rem; }
.usage li { overflow-wrap: anywhere; }
.badge { display: inline-block; padding: 0.05rem 0.35rem; border-radius: 999px; background: #28456e; color: #d6e7ff; font-size: 0.7rem; font-weight: 600; text-transform: uppercase; letter-spacing: 0.03em; }
.toast { position: fixed; left: 50%; bottom: 1.25rem; transform: translateX(-50%) translateY(1rem); padding: 0.5rem 0.85rem; border-radius: 999px; background: #6aa9ff; color: #0c1420; font-weight: 600; opacity: 0; pointer-events: none; transition: opacity 0.12s ease, transform 0.12s ease; }
.toast.show { opacity: 1; transform: translateX(-50%) translateY(0); }
</style>
</head>
<body>
<header class="header">
<h1>Tile gallery</h1>
<p class="warning"><strong>Local use only.</strong> This HTML embeds tile art decoded from your own game files. Do not commit or redistribute it.</p>
<section class="howto">
<h2>Using a picnum in a catalog</h2>
<p>In <code>themes.toml</code>, put a tile number in <code>wall_tiles</code>, <code>floor_tiles</code>, or <code>ceiling_tiles</code>. Each is a list of tile tables with a <code>picnum</code>, for example:</p>
<pre><code>wall_tiles = [{ picnum = 626, note = "BRICK", weight = 1 }]
floor_tiles = [{ picnum = 626, note = "BRICK", weight = 1 }]
ceiling_tiles = [{ picnum = 626, note = "BRICK", weight = 1 }]
door_tile = { picnum = 152, note = "DOORTILE1" }</code></pre>
<p><code>door_tile</code> is one tile table with a <code>picnum</code>. In <code>decor.toml</code>, <code>enemies.toml</code>, and <code>pickups.toml</code>, entries refer to tiles by their <code>names.h</code> name (the <code>name</code> field, for example <code>name = "TREE1"</code>), not by picnum; use the name printed on the card. Click any card to copy its picnum.</p>
</section>
"#;

const HTML_SCRIPT: &str = r#"<script>
(function () {
  "use strict";
  var cards = Array.prototype.slice.call(document.querySelectorAll(".card"));
  var search = document.getElementById("search");
  var namedOnly = document.getElementById("named-only");
  var catalogOnly = document.getElementById("catalog-only");
  var count = document.getElementById("visible-count");
  var toast = document.getElementById("toast");
  var toastTimer = null;

  function showToast(text) {
    if (!toast) return;
    toast.textContent = text;
    toast.classList.add("show");
    if (toastTimer) window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(function () { toast.classList.remove("show"); }, 1200);
  }

  function applyFilters() {
    var query = search ? search.value.trim().toLowerCase() : "";
    var onlyNamed = !!(namedOnly && namedOnly.checked);
    var onlyCatalog = !!(catalogOnly && catalogOnly.checked);
    var visible = 0;
    for (var i = 0; i < cards.length; i++) {
      var card = cards[i];
      var ok = !query || (card.getAttribute("data-search") || "").indexOf(query) !== -1;
      if (onlyNamed && card.getAttribute("data-named") !== "1") ok = false;
      if (onlyCatalog && card.getAttribute("data-catalog") !== "1") ok = false;
      card.style.display = ok ? "" : "none";
      if (ok) visible++;
    }
    if (count) count.textContent = "Showing " + visible + " of " + cards.length + " tiles";
  }

  function copyFallback(text) {
    var area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    var copied = false;
    try { copied = document.execCommand("copy"); } catch (err) { copied = false; }
    document.body.removeChild(area);
    if (copied) {
      showToast("Copied " + text);
    } else {
      window.prompt("Copy picnum", text);
    }
  }

  function copyPicnum(card) {
    var text = card.getAttribute("data-picnum") || "";
    if (!text) return;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        function () { showToast("Copied " + text); },
        function () { copyFallback(text); }
      );
    } else {
      copyFallback(text);
    }
  }

  if (search) search.addEventListener("input", applyFilters);
  if (namedOnly) namedOnly.addEventListener("change", applyFilters);
  if (catalogOnly) catalogOnly.addEventListener("change", applyFilters);
  cards.forEach(function (card) {
    card.addEventListener("click", function () { copyPicnum(card); });
    card.addEventListener("keydown", function (event) {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        copyPicnum(card);
      }
    });
  });
  applyFilters();
})();
</script>
</body>
</html>
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::parse_art_v1_tiles;

    fn palette_with(entries: &[(usize, [u8; 3])]) -> Vec<u8> {
        let mut bytes = vec![0u8; PALETTE_RGB_BYTES];
        for &(index, rgb) in entries {
            bytes[index * 3..index * 3 + 3].copy_from_slice(&rgb);
        }
        bytes
    }

    fn tile(width: u16, height: u16, pixels: Vec<u8>) -> ArtTile {
        ArtTile {
            width,
            height,
            picanm: Picanm::from_disk(0),
            pixels,
        }
    }

    use crate::art::{ParsedArt, Picanm};

    #[test]
    fn palette_scaling_matches_engine_v_shift_two() {
        assert_eq!(Palette::scale_component(0), 0);
        assert_eq!(Palette::scale_component(1), 4);
        assert_eq!(Palette::scale_component(31), 124);
        assert_eq!(Palette::scale_component(63), 252);
        let bytes = palette_with(&[(0, [0, 1, 63]), (1, [10, 20, 30])]);
        let palette = Palette::parse(&bytes).unwrap();
        assert_eq!(palette.rgb(0), [0, 4, 252]);
        assert_eq!(palette.rgb(1), [40, 80, 120]);
        assert!(matches!(
            Palette::parse(&bytes[..767]),
            Err(PaletteError::TooShort { available: 767 })
        ));
    }

    #[test]
    fn decodes_column_major_pixels_and_transparent_255() {
        let bytes = palette_with(&[(1, [1, 2, 3]), (2, [4, 5, 6]), (3, [7, 8, 9])]);
        let palette = Palette::parse(&bytes).unwrap();
        // 2x2 pixels in column-major order:
        // x=0: y=0 -> 1, y=1 -> 2
        // x=1: y=0 -> 3, y=1 -> 255 (transparent)
        let decoded = decode_tile_rgba(&tile(2, 2, vec![1, 2, 3, 255]), &palette).unwrap();
        // Row-major RGBA: (0,0)=1, (1,0)=3, (0,1)=2, (1,1)=transparent.
        assert_eq!(
            decoded,
            vec![
                4, 8, 12, 255, // index 1 scaled
                28, 32, 36, 255, // index 3 scaled
                16, 20, 24, 255, // index 2 scaled
                0, 0, 0, 0, // index 255 transparent
            ]
        );
    }

    #[test]
    fn rejects_pixel_length_mismatch() {
        let palette = Palette::parse(&palette_with(&[])).unwrap();
        assert_eq!(
            decode_tile_rgba(&tile(2, 2, vec![0; 3]), &palette),
            Err(TileDecodeError::PixelLength {
                width: 2,
                height: 2,
                expected: 4,
                actual: 3,
            })
        );
    }

    #[test]
    fn base64_matches_rfc_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    fn read_bits_lsb(stream: &[u8], bit: &mut usize, count: u32) -> u32 {
        let mut value = 0u32;
        for index in 0..count {
            let byte = stream[*bit / 8];
            let bit_value = (byte >> (*bit % 8)) & 1;
            value |= u32::from(bit_value) << index;
            *bit += 1;
        }
        value
    }

    fn decode_fixed_symbol(stream: &[u8], bit: &mut usize) -> u16 {
        let mut code = 0u32;
        let mut length = 0u32;
        loop {
            code = (code << 1) | read_bits_lsb(stream, bit, 1);
            length += 1;
            match length {
                7 => {
                    if code <= 0x17 {
                        return 256 + code as u16;
                    }
                }
                8 => {
                    if (0x30..=0xBF).contains(&code) {
                        return (code - 0x30) as u16;
                    }
                    if (0xC0..=0xC7).contains(&code) {
                        return 280 + (code - 0xC0) as u16;
                    }
                }
                9 => {
                    if (0x190..=0x1FF).contains(&code) {
                        return 144 + (code - 0x190) as u16;
                    }
                    panic!("invalid fixed Huffman code {code:#x}");
                }
                1..=6 => {}
                _ => panic!("invalid fixed Huffman prefix"),
            }
        }
    }

    /// Test-only inflate for our single fixed-Huffman block so the unit test
    /// really verifies compressed pixels, not just chunk headers.
    fn decode_fixed_zlib(stream: &[u8]) -> Vec<u8> {
        assert_eq!(&stream[0..2], &[0x78, 0x01]);
        let mut bit = 16usize;
        assert_eq!(read_bits_lsb(stream, &mut bit, 1), 1); // BFINAL
        assert_eq!(read_bits_lsb(stream, &mut bit, 2), 1); // fixed Huffman
        let mut out = Vec::new();
        loop {
            let symbol = decode_fixed_symbol(stream, &mut bit);
            match symbol {
                0..=255 => out.push(symbol as u8),
                256 => break,
                257..=285 => {
                    let index = (symbol - 257) as usize;
                    let extra = read_bits_lsb(stream, &mut bit, u32::from(LENGTH_EXTRA[index]));
                    let length = usize::from(LENGTH_BASE[index]) + extra as usize;
                    let mut distance_code = 0u32;
                    for _ in 0..5 {
                        distance_code = (distance_code << 1) | read_bits_lsb(stream, &mut bit, 1);
                    }
                    let distance_index = distance_code as usize;
                    assert!(distance_index < DISTANCE_BASE.len());
                    let extra =
                        read_bits_lsb(stream, &mut bit, u32::from(DISTANCE_EXTRA[distance_index]));
                    let distance = usize::from(DISTANCE_BASE[distance_index]) + extra as usize;
                    assert!(distance <= out.len());
                    for _ in 0..length {
                        let byte = out[out.len() - distance];
                        out.push(byte);
                    }
                }
                _ => panic!("unexpected symbol {symbol}"),
            }
        }
        let n = stream.len();
        let stored_adler = u32::from_be_bytes(stream[n - 4..n].try_into().unwrap());
        assert_eq!(stored_adler, adler32(&out));
        out
    }

    fn png_idat(png: &[u8]) -> (u32, u32, Vec<u8>) {
        assert_eq!(&png[0..8], &PNG_SIGNATURE);
        let mut offset = 8usize;
        let mut chunks = Vec::new();
        let mut idat = Vec::new();
        let mut width = 0;
        let mut height = 0;
        while offset < png.len() {
            let len = u32::from_be_bytes(png[offset..offset + 4].try_into().unwrap()) as usize;
            let kind = &png[offset + 4..offset + 8];
            let data = &png[offset + 8..offset + 8 + len];
            let crc_at = offset + 8 + len;
            let stored = u32::from_be_bytes(png[crc_at..crc_at + 4].try_into().unwrap());
            assert_eq!(stored, png_crc32(kind.try_into().unwrap(), data));
            let kind_str = std::str::from_utf8(kind).unwrap().to_string();
            if kind_str == "IHDR" {
                width = u32::from_be_bytes(data[0..4].try_into().unwrap());
                height = u32::from_be_bytes(data[4..8].try_into().unwrap());
                assert_eq!(data[8], 8);
                assert_eq!(data[9], 6);
            }
            if kind_str == "IDAT" {
                idat.extend_from_slice(data);
            }
            chunks.push(kind_str);
            offset = crc_at + 4;
        }
        assert_eq!(chunks, vec!["IHDR", "IDAT", "IEND"]);
        (width, height, idat)
    }

    #[test]
    fn png_encoder_has_valid_chunks_and_round_trips_compressed_pixels() {
        let rgba = [255u8, 0, 0, 255];
        let png = encode_png_rgba(1, 1, &rgba).unwrap();
        let (width, height, idat) = png_idat(&png);
        assert_eq!((width, height), (1, 1));
        assert_eq!(decode_fixed_zlib(&idat), vec![0, 255, 0, 0, 255]);

        // A patterned image exercises literals, length/distance matches, and
        // repeated rows through the fixed-Huffman encoder.
        let mut rgba = Vec::new();
        let mut expected_raw = Vec::new();
        for y in 0..12u8 {
            expected_raw.push(0);
            for x in 0..12u8 {
                let pixel = match (x + y) % 4 {
                    0 => [255, 0, 0, 255],
                    1 => [0, 255, 0, 255],
                    2 => [0, 0, 0, 0],
                    _ => [x * 17, y * 19, 7, 255],
                };
                rgba.extend_from_slice(&pixel);
                expected_raw.extend_from_slice(&pixel);
            }
        }
        let png = encode_png_rgba(12, 12, &rgba).unwrap();
        let (width, height, idat) = png_idat(&png);
        assert_eq!((width, height), (12, 12));
        assert_eq!(decode_fixed_zlib(&idat), expected_raw);
        assert_eq!(encode_png_rgba(12, 12, &rgba).unwrap(), png);

        assert!(matches!(
            encode_png_rgba(1, 1, &[0; 3]),
            Err(PngError::LengthMismatch { .. })
        ));
    }

    #[test]
    fn zlib_compressor_round_trips_long_runs_bytes_and_empty_input() {
        assert_eq!(decode_fixed_zlib(&zlib_compress(&[])), Vec::<u8>::new());
        assert_eq!(length_code(3), (257, 0, 0));
        assert_eq!(length_code(10), (264, 0, 0));
        assert_eq!(length_code(11), (265, 1, 0));
        assert_eq!(length_code(257), (284, 5, 30));
        assert_eq!(length_code(258), (285, 0, 0));
        assert_eq!(distance_code(1), (0, 0, 0));
        assert_eq!(distance_code(4), (3, 0, 0));
        assert_eq!(distance_code(5), (4, 1, 0));
        assert_eq!(distance_code(32768), (29, 13, 8191));

        let mut data = Vec::new();
        data.extend(std::iter::repeat_n(7u8, 1000));
        data.extend(0u8..=255);
        // Deterministic pseudo-random bytes followed by a repeat of the start
        // of the block; the encoder must keep matches inside the 32K window.
        let mut state = 0x1234_5678u32;
        let mut filler = Vec::with_capacity(40_000);
        for _ in 0..40_000 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            filler.push((state >> 24) as u8);
        }
        data.extend_from_slice(&filler);
        data.extend_from_slice(&filler[0..300]);
        let start = data[0..290].to_vec();
        data.extend_from_slice(&start);
        let stream = zlib_compress(&data);
        assert_eq!(decode_fixed_zlib(&stream), data);
    }

    #[test]
    fn tile_filter_checks_inclusive_range_and_both_dimensions() {
        let filter = TileFilter {
            range: Some((10, 20)),
            min_size: 16,
        };
        assert!(filter.accepts(10, 16, 16));
        assert!(filter.accepts(20, 32, 16));
        assert!(!filter.accepts(9, 32, 32));
        assert!(!filter.accepts(21, 32, 32));
        assert!(!filter.accepts(15, 15, 32));
        assert!(!filter.accepts(15, 32, 15));
        assert!(TileFilter::default().accepts(0, 0, 0));
    }

    #[test]
    fn catalog_usage_collects_theme_and_resolved_sprite_entries() {
        let names_text = "#define BRICK 626\n#define DOORTILE1 152\n#define TREE1 908\n#define LIZTROOP 1680\n#define COLA 51\n";
        let names = crate::catalog::parse_names_h(&CatalogText {
            path: "names.h",
            text: names_text,
        })
        .unwrap();
        let themes = r#"
[[theme]]
name = "fixture"
wall_tiles = [{ picnum = 626, note = "BRICK" }, { placeholder = true, note = "todo" }]
floor_tiles = [{ picnum = 626, note = "BRICK" }]
ceiling_tiles = [{ picnum = 626, note = "BRICK" }]
door_tile = { picnum = 152, note = "DOORTILE1" }
"#;
        let decor = r#"
[[decor]]
name = "TREE1"
group = "fixture"
"#;
        let enemies = r#"
[[enemy]]
name = "LIZTROOP"
tier = 1
min_difficulty = 1
weight = 1
clearance = 1
room_types = ["monster_den"]
"#;
        let pickups = r#"
[[pickup]]
name = "COLA"
kind = "health"
"#;
        let files = CatalogUsageFiles {
            themes: Some(CatalogText {
                path: "themes.toml",
                text: themes,
            }),
            decor: Some(CatalogText {
                path: "decor.toml",
                text: decor,
            }),
            enemies: Some(CatalogText {
                path: "enemies.toml",
                text: enemies,
            }),
            pickups: Some(CatalogText {
                path: "pickups.toml",
                text: pickups,
            }),
        };
        let usage = collect_catalog_usage(&files, Some(&names)).unwrap();
        assert_eq!(
            usage.uses_for(626),
            &[
                "themes.toml: theme `fixture` wall_tiles[0]".to_string(),
                "themes.toml: theme `fixture` floor_tiles[0]".to_string(),
                "themes.toml: theme `fixture` ceiling_tiles[0]".to_string(),
            ]
        );
        assert_eq!(
            usage.uses_for(152),
            &["themes.toml: theme `fixture` door_tile".to_string()]
        );
        assert_eq!(
            usage.uses_for(908),
            &["decor.toml: decor `TREE1` (group `fixture`)".to_string()]
        );
        assert_eq!(
            usage.uses_for(1680),
            &["enemies.toml: enemy `LIZTROOP`".to_string()]
        );
        assert_eq!(
            usage.uses_for(51),
            &["pickups.toml: pickup `COLA` (health)".to_string()]
        );
        assert!(usage.uses_for(999).is_empty());
        assert!(usage.warnings().is_empty());
    }

    #[test]
    fn catalog_usage_reports_unknown_names_and_bad_toml() {
        let names_text = "#define COLA 51\n";
        let names = crate::catalog::parse_names_h(&CatalogText {
            path: "names.h",
            text: names_text,
        })
        .unwrap();
        let decor = "[[decor]]\nname = \"MISSING\"\n";
        let files = CatalogUsageFiles {
            decor: Some(CatalogText {
                path: "decor.toml",
                text: decor,
            }),
            ..Default::default()
        };
        let usage = collect_catalog_usage(&files, Some(&names)).unwrap();
        assert_eq!(usage.warnings().len(), 1);
        assert!(usage.warnings()[0].contains("MISSING"));

        let bad = CatalogUsageFiles {
            themes: Some(CatalogText {
                path: "themes.toml",
                text: "[[theme]\n",
            }),
            ..Default::default()
        };
        assert!(matches!(
            collect_catalog_usage(&bad, Some(&names)),
            Err(CatalogUsageError::InvalidToml { .. })
        ));

        let range = r#"
[[theme]]
name = "bad"
wall_tiles = [{ picnum = 40000, note = "too high" }]
"#;
        let bad_range = CatalogUsageFiles {
            themes: Some(CatalogText {
                path: "themes.toml",
                text: range,
            }),
            ..Default::default()
        };
        assert!(matches!(
            collect_catalog_usage(&bad_range, Some(&names)),
            Err(CatalogUsageError::PicnumOutOfRange { picnum: 40000, .. })
        ));
    }

    fn sample_tile_art() -> ParsedArt {
        // 2x1 tile with pixels [1, 255]; picanm num=2, forward, speed 3.
        let disk = (3u32 << 24) | (2u32 << 6) | 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1i32.to_le_bytes());
        bytes.extend_from_slice(&1i32.to_le_bytes());
        bytes.extend_from_slice(&7i32.to_le_bytes());
        bytes.extend_from_slice(&7i32.to_le_bytes());
        bytes.extend_from_slice(&2i16.to_le_bytes());
        bytes.extend_from_slice(&1i16.to_le_bytes());
        bytes.extend_from_slice(&disk.to_le_bytes());
        bytes.extend_from_slice(&[1, 255]);
        parse_art_v1_tiles(&bytes).unwrap()
    }

    #[test]
    fn renders_expected_cards_escapes_text_and_has_no_external_urls() {
        let palette = Palette::parse(&palette_with(&[(1, [2, 3, 4])])).unwrap();
        let parsed = sample_tile_art();
        let art = &parsed.tiles[&7];
        let evil = "<script>alert(\"x\")</script> & 'quote'".to_string();
        let uses = vec!["themes.toml: theme `x` <b>".to_string()];
        let names = vec![evil.clone()];
        let views = vec![GalleryTileView {
            picnum: 7,
            names: &names,
            tile: art,
            catalog_uses: &uses,
        }];
        let html = render_gallery_html(
            &views,
            &palette,
            GalleryRenderOptions {
                catalog_enabled: true,
            },
        )
        .unwrap();

        assert!(html.contains("data-picnum=\"7\""));
        assert!(html.contains("2 &times; 1 px"));
        assert!(html.contains("anim: 3 frames, forward, speed 3"));
        assert!(html.contains("loading=\"lazy\""));
        assert!(html.contains("image-rendering: pixelated"));
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("id=\"catalog-only\""));
        assert!(html.contains("themes.toml: theme `x` &lt;b&gt;"));
        assert!(html
            .contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; &#39;quote&#39;"));
        assert!(!html.contains("<script>alert"));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
        assert!(!html.contains("src=\"http"));
        assert!(html.contains("wall_tiles"));
        assert!(html.contains("floor_tiles"));
        assert!(html.contains("ceiling_tiles"));
        assert!(html.contains("door_tile"));

        let again = render_gallery_html(
            &views,
            &palette,
            GalleryRenderOptions {
                catalog_enabled: true,
            },
        )
        .unwrap();
        assert_eq!(html, again);
    }

    #[test]
    fn unnamed_tile_omits_catalog_controls_when_disabled() {
        let palette = Palette::parse(&palette_with(&[(1, [2, 3, 4])])).unwrap();
        let parsed = sample_tile_art();
        let art = &parsed.tiles[&7];
        let views = vec![GalleryTileView {
            picnum: 7,
            names: &[],
            tile: art,
            catalog_uses: &[],
        }];
        let html = render_gallery_html(
            &views,
            &palette,
            GalleryRenderOptions {
                catalog_enabled: false,
            },
        )
        .unwrap();
        assert!(!html.contains("id=\"catalog-only\""));
        assert!(html.contains("(no name)"));
        assert!(html.contains("data-named=\"0\""));
        assert!(html.contains("data-catalog=\"0\""));
    }
}
