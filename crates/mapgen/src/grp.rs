//! Build GRP container parser (pure, no I/O).
//!
//! Used by `tile-gallery --grp` to read `TILES*.ART` and `PALETTE.DAT` from a
//! user-supplied `DUKE3D.GRP`. No game data is read by the library itself; the
//! CLI hands in the bytes it read.
//!
//! Verified format (`vendor-ref/eduke32/source/tools/src/kgroup.cpp` lines
//! 148-150 and `kextract.cpp` lines 66-88; `source/build/src/vfs.cpp` lines
//! 528-550; `source/build/src/kplib.cpp` lines 2519-2546):
//!
//! ```text
//! 12 bytes  "KenSilverman" magic (no NUL)
//! u32 LE    numfiles
//! numfiles * 16-byte directory records:
//!   12 bytes  filename (NUL-terminated or exactly 12 chars; ASCII)
//!   u32 LE    file length in bytes
//! file data for each directory entry, in directory order (concatenated)
//! ```
//!
//! File data starts at `(numfiles + 1) * 16` (`kextract.cpp` line 150;
//! `vfs.cpp` line 539). The engine looks up names case-insensitively
//! (`kplib.cpp` lines 2409-2427 and `kplib.h` lines 55-62; `vfs.cpp` lines
//! 804-815 via the ASCII `toupperlookup` table at `vfs.cpp` lines 21-39) and
//! searches directory entries from the end, so a later duplicate entry wins
//! (`vfs.cpp:804`; `kplib.cpp:2535,2542` prepends each later node to the hash
//! chain).
//!
//! The library never copies real game art; callers keep the bytes local.

use std::collections::BTreeMap;

/// One file record in a GRP directory, as a byte range inside the container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrpEntry {
    pub name: String,
    pub offset: usize,
    pub length: usize,
}

/// Why a byte slice is not a readable Build GRP container.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GrpError {
    #[error("GRP data is too short: needed at least {needed} bytes, got {available}")]
    TooShort { needed: usize, available: usize },
    #[error("not a Build GRP file: expected the 12-byte KenSilverman header")]
    BadMagic,
    #[error("GRP entry {index} ({name}) extends past the file data: needed {needed} bytes, got {available}")]
    TruncatedEntry {
        index: usize,
        name: String,
        needed: usize,
        available: usize,
    },
}

/// A parsed GRP directory. Offsets and lengths refer to the original bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrpArchive {
    entries: Vec<GrpEntry>,
}

impl GrpArchive {
    /// Parse the 16-byte header, directory, and validate every entry's byte
    /// range against the container length.
    pub fn parse(bytes: &[u8]) -> Result<Self, GrpError> {
        if bytes.len() < 16 {
            return Err(GrpError::TooShort {
                needed: 16,
                available: bytes.len(),
            });
        }
        if &bytes[0..12] != b"KenSilverman" {
            return Err(GrpError::BadMagic);
        }
        let numfiles = u32::from_le_bytes(bytes[12..16].try_into().expect("4 bytes")) as usize;
        let dir_bytes = numfiles.checked_mul(16).ok_or(GrpError::TooShort {
            needed: usize::MAX,
            available: bytes.len(),
        })?;
        let dir_end = 16usize.checked_add(dir_bytes).ok_or(GrpError::TooShort {
            needed: usize::MAX,
            available: bytes.len(),
        })?;
        if dir_end > bytes.len() {
            return Err(GrpError::TooShort {
                needed: dir_end,
                available: bytes.len(),
            });
        }

        let mut entries = Vec::with_capacity(numfiles.min(1024));
        let mut offset = dir_end;
        for index in 0..numfiles {
            let record = &bytes[16 + index * 16..16 + (index + 1) * 16];
            let raw_name = &record[0..12];
            let name_len = raw_name.iter().position(|&b| b == 0).unwrap_or(12);
            // GRP directory names are ASCII in practice; lossy keeps the parser
            // total and lookup compares ASCII case-insensitively.
            let name = String::from_utf8_lossy(&raw_name[..name_len]).into_owned();
            let length = u32::from_le_bytes(record[12..16].try_into().expect("4 bytes")) as usize;
            let end = offset
                .checked_add(length)
                .ok_or_else(|| GrpError::TruncatedEntry {
                    index,
                    name: name.clone(),
                    needed: usize::MAX,
                    available: bytes.len(),
                })?;
            if end > bytes.len() {
                return Err(GrpError::TruncatedEntry {
                    index,
                    name,
                    needed: end,
                    available: bytes.len(),
                });
            }
            entries.push(GrpEntry {
                name,
                offset,
                length,
            });
            offset = end;
        }
        Ok(Self { entries })
    }

    pub fn entries(&self) -> &[GrpEntry] {
        &self.entries
    }

    /// Case-insensitive lookup matching the engine. A later duplicate entry
    /// wins (`vfs.cpp:804` searches from `numfiles - 1` down to 0).
    pub fn lookup(&self, name: &str) -> Option<&GrpEntry> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    /// Bytes of the named entry, if present.
    pub fn data<'a>(&self, bytes: &'a [u8], name: &str) -> Option<&'a [u8]> {
        let entry = self.lookup(name)?;
        let end = entry.offset.checked_add(entry.length)?;
        bytes.get(entry.offset..end)
    }

    /// Every `TILES*.ART` entry in engine load order (case-insensitive name
    /// order, so TILES000, TILES001, ...). Duplicate names collapse to the
    /// later directory entry, matching the engine lookup. The returned order
    /// is sorted and deterministic; later entries override duplicate picnums.
    pub fn tile_art_entries(&self) -> Vec<&GrpEntry> {
        let mut by_name: BTreeMap<String, &GrpEntry> = BTreeMap::new();
        for entry in &self.entries {
            let upper = entry.name.to_ascii_uppercase();
            if upper.starts_with("TILES") && upper.ends_with(".ART") {
                by_name.insert(upper, entry);
            }
        }
        by_name.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_grp(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"KenSilverman");
        out.extend_from_slice(&(files.len() as u32).to_le_bytes());
        for (name, data) in files {
            let mut raw = [0u8; 12];
            let bytes = name.as_bytes();
            assert!(bytes.len() <= 12);
            raw[..bytes.len()].copy_from_slice(bytes);
            out.extend_from_slice(&raw);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        }
        for (_, data) in files {
            out.extend_from_slice(data);
        }
        out
    }

    #[test]
    fn parses_entries_and_looks_up_names_case_insensitively() {
        let bytes = build_grp(&[
            ("TILES000.ART", b"art-zero"),
            ("Palette.DAT", b"pal"),
            ("README.TXT", b"readme"),
        ]);
        let grp = GrpArchive::parse(&bytes).expect("valid GRP");
        assert_eq!(grp.entries().len(), 3);
        assert_eq!(grp.data(&bytes, "tiles000.art"), Some(&b"art-zero"[..]));
        assert_eq!(grp.data(&bytes, "PALETTE.dat"), Some(&b"pal"[..]));
        assert_eq!(grp.data(&bytes, "README.TXT"), Some(&b"readme"[..]));
        assert_eq!(grp.data(&bytes, "missing.dat"), None);
    }

    #[test]
    fn tile_art_entries_are_sorted_and_skip_other_files() {
        let bytes = build_grp(&[
            ("PALETTE.DAT", b"p"),
            ("TILES010.ART", b"ten"),
            ("TILES002.ART", b"two"),
            ("TILES000.ART", b"zero"),
            ("NOTES.TXT", b"n"),
        ]);
        let grp = GrpArchive::parse(&bytes).unwrap();
        let names: Vec<&str> = grp
            .tile_art_entries()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["TILES000.ART", "TILES002.ART", "TILES010.ART"]);
    }

    #[test]
    fn later_duplicate_directory_entries_win() {
        let bytes = build_grp(&[("TILES000.ART", b"old"), ("tiles000.art", b"new-data")]);
        let grp = GrpArchive::parse(&bytes).unwrap();
        assert_eq!(grp.data(&bytes, "TILES000.ART"), Some(&b"new-data"[..]));
        let arts = grp.tile_art_entries();
        assert_eq!(arts.len(), 1);
        assert_eq!(arts[0].length, b"new-data".len());
    }

    #[test]
    fn accepts_names_without_a_terminating_nul() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"KenSilverman");
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(b"TWELVE_CHARS");
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(b"ok");
        let grp = GrpArchive::parse(&bytes).unwrap();
        assert_eq!(grp.lookup("twelve_chars").unwrap().length, 2);
    }

    #[test]
    fn rejects_bad_magic_and_truncated_data() {
        assert!(matches!(
            GrpArchive::parse(b"short"),
            Err(GrpError::TooShort { .. })
        ));
        let mut bad = build_grp(&[("A.DAT", b"x")]);
        bad[0] = b'X';
        assert_eq!(GrpArchive::parse(&bad), Err(GrpError::BadMagic));

        let truncated = build_grp(&[("A.DAT", b"abcd")]);
        let cut = &truncated[..truncated.len() - 1];
        assert!(matches!(
            GrpArchive::parse(cut),
            Err(GrpError::TruncatedEntry { index: 0, .. })
        ));
    }
}
