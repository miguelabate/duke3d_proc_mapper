//! Build coordinate newtypes.
//!
//! Tile counts, horizontal Build units, and stored z cannot be mixed: each is
//! a distinct type. The conversions that *are* allowed are the ones verified
//! against the engine (one tile = 1024 x/y units; one editor height pixel =
//! 256 stored z units). See `docs/verify.md` and `docs/decisions.md`.

/// One Build grid tile, in x/y units.
///
/// Verified in Ken's `buildinf.txt` ("1024 = largest grid size") and in the
/// Mapster32 grid readout (`2048 >> grid`, so grid 1 is 1024). SPEC.md calls
/// this the grid unit.
pub const TILE_XY: i32 = 1024;

/// Stored z units per editor "pixel" of height (`<< 8`).
///
/// The editor prints pixel height as `(floorz - ceilingz) >> 8` and creates a
/// new sector at `±(32 << 8)`. Duke's standing camera offset is `40 << 8`.
/// Ken's older note says z is shifted by 4; that disagrees with the code that
/// actually loads the map. The conflict is recorded in `docs/decisions.md`.
pub const Z_PER_PIXEL: i32 = 256;

/// A count of tiles. Not a Build x/y coordinate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct TileCount(i32);

impl TileCount {
    pub const fn new(tiles: i32) -> Self {
        Self(tiles)
    }

    pub const fn get(self) -> i32 {
        self.0
    }
}

/// A horizontal Build coordinate (map x or y). Not a z, and not a tile count.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct BuildXy(i32);

impl BuildXy {
    pub const fn new(units: i32) -> Self {
        Self(units)
    }

    pub const fn get(self) -> i32 {
        self.0
    }

    /// Convert a tile count into Build x/y units (`tiles * 1024`).
    pub const fn from_tiles(tiles: TileCount) -> Self {
        Self(tiles.get() * TILE_XY)
    }
}

/// A vertical coordinate in the units stored in a v7 map (sector z, sprite z,
/// player start z). Not an x/y, and not a raw pixel count.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ScaledZ(i32);

impl ScaledZ {
    pub const fn new(stored: i32) -> Self {
        Self(stored)
    }

    pub const fn get(self) -> i32 {
        self.0
    }

    /// Editor/Duke pixel height to stored z. Positive pixels go downward,
    /// because Build z increases downward.
    pub const fn from_pixels(pixels: i32) -> Self {
        Self(pixels * Z_PER_PIXEL)
    }
}

/// A Build angle stored the way the map header stores it.
///
/// The engine's convention (buildinf.txt) is 0..=2047, 0 facing +X, increasing
/// clockwise. `enginePrepareLoadBoard` masks the loaded angle with 2047. This
/// newtype does not mask: the reader keeps the raw `i16` so a round-trip is
/// byte-identical. Generated maps use [`BuildAngle::canonical`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct BuildAngle(i16);

impl BuildAngle {
    pub const fn new(raw: i16) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> i16 {
        self.0
    }

    /// An angle already in the engine's 0..2048 range.
    pub const fn canonical(raw: i16) -> Option<Self> {
        if raw >= 0 && raw < 2048 {
            Some(Self(raw))
        } else {
            None
        }
    }

    pub const fn is_canonical(self) -> bool {
        self.0 >= 0 && self.0 < 2048
    }
}

/// A tile number (`picnum`). Tile 0 is a real ART tile, not a blank to fill in.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct PicNum(i16);

impl PicNum {
    pub const fn new(picnum: i16) -> Self {
        Self(picnum)
    }

    pub const fn get(self) -> i16 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_and_pixel_conversions_use_verified_scales() {
        assert_eq!(BuildXy::from_tiles(TileCount::new(8)).get(), 8192);
        assert_eq!(BuildXy::from_tiles(TileCount::new(-4)).get(), -4096);
        assert_eq!(ScaledZ::from_pixels(32).get(), 32 << 8);
        assert_eq!(ScaledZ::from_pixels(-32).get(), -(32 << 8));
    }

    #[test]
    fn units_do_not_share_a_type() {
        // Compile-time intent: these are different types, so a caller cannot
        // pass a z where an x is required. The assertions just lock the scales.
        let xy = BuildXy::from_tiles(TileCount::new(1));
        let z = ScaledZ::from_pixels(1);
        assert_ne!(xy.get(), z.get());
    }
}
