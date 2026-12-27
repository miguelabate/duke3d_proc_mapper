# Duke Nukem 3D file formats

A didactic reference for the files that make up a Duke Nukem 3D installation
(the `DUKE3D.GRP` container and the loose files around it), what the engine
uses each one for, and what this tool does with it.

This page is documentation only: it does not change generator output. The
generator itself still works from catalogs and `.map` files, not from game
assets at generation time. The exact option list is in
[docs/cli.md](cli.md), catalog fields are in
[docs/catalog-schema.md](catalog-schema.md), and the engine constants behind
this page are verified in [docs/verify.md](verify.md).

> **Game data is copyrighted.** `DUKE3D.GRP`, `TILES*.ART`, `PALETTE.DAT`,
> official `.MAP` files, sounds, music and CON files are game data. Do not
> commit, publish or redistribute them, or extracts from them. The local
> `tile-gallery` HTML embeds decoded game art from your own files and is also
> for local use only (`*.gallery.html` is git-ignored, as are `*.GRP` and
> `*.ART`). This repository contains only code, synthetic tests, and factual
> engine references.

## Quick overview: what this tool reads, writes, or ignores

`duke3d-mapgen` never needs a GRP to generate or validate a map. It reads game
files only when you explicitly point one of the catalog/gallery commands at
them.

| File type | What it is | This tool | Command / flag | Code |
|---|---|---|---|---|
| `DUKE3D.GRP` | Build container holding the game's files | **Reads** only for the gallery; never writes | `tile-gallery --grp <DUKE3D.GRP>` | [grp.rs](../crates/mapgen/src/grp.rs) |
| `TILES###.ART` | Indexed tile art (textures, sprites, fonts) | **Reads** header heights for drafts; **reads** headers + pixels for the gallery; `generate` never reads ART | `init-catalog --art <path>`; `tile-gallery --art <path>` or inside `--grp` | [art.rs](../crates/mapgen/src/art.rs), [gallery.rs](../crates/mapgen/src/gallery.rs) |
| `PALETTE.DAT` | 6-bit RGB palette, shade tables, translucency table | **Reads** the first 768 bytes for the gallery; ignores the rest | `tile-gallery --palette <PALETTE.DAT>` (or inside `--grp`) | [gallery.rs](../crates/mapgen/src/gallery.rs) |
| `LOOKUP.DAT` | Palette-number remaps and extra base palettes | **Ignores** | — | — |
| `TABLES.DAT` | Legacy Build lookup tables | **Ignores** (EDuke32 computes its tables) | — | — |
| `*.MAP` | Build version 7 level (header, sectors, walls, sprites) | **Writes** generated maps; **reads** user maps for harvesting and tests | `generate`, `generate-room`, `generate-two-rooms`, `--out`; `init-catalog --harvest-maps` / `--shareware-maps` | [mapfile.rs](../crates/mapgen/src/mapfile.rs) |
| `GAME.CON`, `DEFS.CON`, `USER.CON`, extra `.CON` | Game script: actors, levels, sounds, music, tunables | **Reads** `actor`/`useractor` and `define` only, for `init-catalog`; `generate` never reads CON | `init-catalog --con <file>` (repeatable) | [catalog/con.rs](../crates/mapgen/src/catalog/con.rs) |
| `names.h` | EDuke32 C header mapping names to picnums | **Reads** for names; not shipped in the GRP | `init-catalog --names-h`; `generate --names-h`; `tile-gallery --names-h` | [catalog/names.rs](../crates/mapgen/src/catalog/names.rs) |
| `*.VOC`, `*.WAV`, `*.OGG`, `*.FLAC` | Sound effects | **Ignores** | — | — |
| `*.MID` | Music | **Ignores** | — | — |
| `*.DMO`, `*.EDM` | Demos (classic `.DMO`; EDuke32 `.EDM`) | **Ignores** | — | — |
| `*.ESV` | Save games | **Ignores** | — | — |
| `DUKE3D.CFG`, `eduke32.cfg`, `mapster32.cfg`, `settings.cfg`, `autoexec.cfg` | Game/editor configuration and bind scripts | **Ignores** | — | — |
| `duke3d.def` / `*.def` | EDuke32 definitions: models, high-res textures, palettes, map info | **Ignores** | — | — |
| `*.grpinfo` | Text metadata identifying a GRP and its script/defines | **Ignores** | — | — |
| `*.ANM`, `*.TMB`, `*.BIN` | Intro animations and other engine data | **Ignores** | — | — |

The tool's own `catalogs/*.toml`, `data/name-patterns.toml` and
`names.resolved.toml` are **not** Duke 3D files; they are this project's
formats, documented in [docs/catalog-schema.md](catalog-schema.md).

## How the format facts were checked

Unless stated otherwise, "source" paths below are relative to the pinned
EDuke32 checkout in `vendor-ref/eduke32` (recreate it with
[scripts/init-vendor-ref.sh](../scripts/init-vendor-ref.sh); the checkout is
git-ignored and never committed). The pinned commit and line references are
recorded in [docs/verify.md](verify.md). Local observations were made
read-only on 2026-12-27 against a local Duke 3D directory's
44,356,548-byte `DUKE3D.GRP` and loose CON files; no game bytes were copied
into the repository. When something could not be verified, this page says so
explicitly.

---

## `DUKE3D.GRP` — the container

**What it is.** The classic Build group file: the main Duke Nukem 3D data
archive. It holds the tiles (`TILES###.ART`), palette files (`PALETTE.DAT`,
`LOOKUP.DAT`, `TABLES.DAT`), maps (`*.MAP`), sounds, music, demos, CON files
and animations in a single file. A loose file with the same name can also be
found on the search path; the engine looks in mounted groups and search paths.

**Engine structure** (verified in `source/tools/src/kgroup.cpp` lines 148-158,
`source/tools/src/kextract.cpp` lines 66-88 and 150,
`source/build/src/vfs.cpp` lines 528-550 and 804, and
`source/build/src/kplib.cpp` lines 2409-2427 and 2519-2546; see
[docs/verify.md](verify.md)):

```text
12 bytes    "KenSilverman" magic (no NUL terminator)
u32 LE      numfiles
numfiles * 16-byte directory records, in order:
    12 bytes  filename (ASCII; NUL-terminated, or exactly 12 characters)
    u32 LE    file length in bytes
file data    the files' bytes concatenated in directory order
```

File data starts at `(numfiles + 1) * 16` bytes (`kextract.cpp:150`,
`vfs.cpp:539`). There is no compression and no per-entry offset in the
directory: an entry's offset is the sum of the lengths of the entries before
it. The parser in [grp.rs](../crates/mapgen/src/grp.rs) implements exactly
this layout and validates every entry's byte range before returning it.

**Engine lookup rules.** Names are compared **case-insensitively** with ASCII
upper-casing (`vfs.cpp:21-39`, `804-815`; `kplib.cpp:2409-2427`;
`kplib.h:55-62`). Directory entries are searched **from the end**, so a later
duplicate entry wins (`vfs.cpp:804`; `kplib.cpp:2535,2542`). `TILES###.ART`
files are loaded in ascending indexed name order (`TILES000.ART`,
`TILES001.ART`, ...) by `artLoadFiles` (`source/build/src/tiles.cpp:485-505`,
`597-625`), so a later ART file overwrites earlier metadata for the same
picnum.

**What this tool does.** Only `tile-gallery --grp` opens a GRP. It reads
`PALETTE.DAT` and every `TILES*.ART` entry (case-insensitive name match,
sorted by name, later duplicate entries winning), and ignores all other
entries. It never writes or modifies a GRP, and `generate`/`init-catalog` do
not read one (`init-catalog --art` takes loose ART paths). The parser lives
in [crates/mapgen/src/grp.rs](../crates/mapgen/src/grp.rs); the CLI reads the
bytes and the library parses them.

**Local observation.** The local `DUKE3D.GRP` on 2026-12-27 had 456 entries:
20 `TILES*.ART`, 41 `.MAP`, 331 `.VOC`, 42 `.MID`, 11 `.ANM`, 3 `.DMO`,
3 `.CON` (`DEFS.CON`, `GAME.CON`, `USER.CON`), 3 `.DAT`, 1 `.TMB`, 1 `.BIN`.
There were no `.WAV`, `.OGG` or `.FLAC` files in that GRP.

**Gotchas.**

- The 12-byte directory name is easy to truncate or mis-read if you treat the
  header as a text line. Names are not necessarily NUL-terminated when they
  use all 12 bytes.
- A GRP can contain duplicate names; this tool and EDuke32 both resolve them
  as "later directory entry wins".
- `DUKE3D.GRP` is not a ZIP and not a tar archive; it is the simple
  KenSilverman format above.
- `tile-gallery --grp` cannot be combined with `--art` or `--palette`; those
  are the separate-files mode (see [docs/cli.md](cli.md#tile-gallery)).

---

## `TILES###.ART` — tile artwork

**What it is.** Build's indexed-colour tile files. Textures, wall/floor
patches, sprites, fonts and HUD graphics are all numbered **tiles** (picnums,
0..`MAXTILES-1`). The files are named `TILES###.ART` (`TILES000.ART`,
`TILES001.ART`, and so on); the engine keeps opening consecutive numbered
files until one is missing (`source/build/doc/buildinf.txt` lines 25-53;
`source/build/src/tiles.cpp:485-505`). `MAXTILES` is 30720 and
`MAXUSERTILES` is `MAXTILES - 256` = 30464 (`source/build/include/build.h`
lines 94-95).

**Header and manifest.** ART version 1 is little-endian
(`source/build/doc/buildinf.txt` lines 25-106; verified against
`artReadHeader`/`artReadHeaderFromBuffer` in
`source/build/src/tiles.cpp:302-368` and `artReadManifest` at `396-429`).
EDuke32 also accepts an optional 8-byte `"BUIL"` + `"DRAT"` signature before
the version (`tiles.cpp:307-320`). The layout parsed by
[crates/mapgen/src/art.rs](../crates/mapgen/src/art.rs) is:

```text
i32 LE  artversion = 1          (optionally preceded by 8 bytes "BUILDRAT")
i32 LE  numtiles                (ignored by EDuke32; count is from the range)
i32 LE  localtilestart          first picnum in this file
i32 LE  localtileend            last picnum in this file (inclusive)
i16 LE  tilesizx[numtiles]      width of each tile, in pixels
i16 LE  tilesizy[numtiles]      height of each tile, in pixels
u32 LE  picanm[numtiles]        animation/offset attributes (see below)
...     pixel payloads          one width*height byte block per non-empty tile,
                                in tile order; empty slots contribute no bytes
```

The tile range must satisfy `0 <= localtilestart <= localtileend <
MAXUSERTILES` (30464). The number of manifest entries is really
`localtileend - localtilestart + 1`; the stored `numtiles` is not trusted.
A slot with `width == 0` or `height == 0` is an empty tile: it is skipped and
has no pixel bytes (`tiles.cpp` `artReadManifest` lines 410, 415-416, and
`artPreloadFile` lines 436-452). Pixel data is stored **column-major**: the
byte for screen pixel `(x, y)` is `pixels[x * height + y]`
(`buildinf.txt` lines 94-106; `tiles.cpp` `artConvertRGB` line 819;
`source/build/src/engine.cpp` line 2018; `tiles.cpp` `tileCopySection`
lines 880-881). Each byte is a palette index from `PALETTE.DAT`; index
**255 is transparent/masked** (`tiles.cpp:821-822`; `tiles.cpp:880-884`;
`engine.cpp:3418`; `polymost.cpp:2732`).

**`picanm` bits.** Each tile's `picanm` is a 32-bit little-endian word. The
on-disk layout is in `source/build/doc/buildinf.txt` lines 65-88 and is
decoded by `tileConvertAnimFormat` (`source/build/src/tiles.cpp:385-394`;
`picanm_t` fields in `source/build/include/build.h:939-968`):

| Bits | Width | Meaning | Notes |
|---|---|---|---|
| 0-5 | 6 | animate number | 0..63; the animation cycles through `num + 1` tiles including this one (`engine.cpp` `animateoffs`, `2484-2507`) |
| 6-7 | 2 | animate type | 0 none, 1 oscillate, 2 forward, 3 backward (`build.h:943-949`) |
| 8-15 | 8 | x offset | signed byte, in pixels |
| 16-23 | 8 | y offset | signed byte, in pixels; also affects sprite/wall vertical sizing and use rays (`engine.cpp:12597-12600`) |
| 24-27 | 4 | animate speed | 0..15; the engine shifts the animation clock by this value (`engine.cpp:2491`) |
| 28-31 | 4 | unused on disk | EDuke32 masks the high byte with `& 15` in `tileConvertAnimFormat` |

The comment `PICANM_MISC_MASK`/`PICANM_TEXHITSCAN_BIT`/`PICANM_NOFULLBRIGHT_BIT`
in `build.h:950-952` describes runtime `.def` flags layered into the high
nibble; those are not additional on-disk ART bits in this format.

**What the tool does.**

- `init-catalog --art <dir or TILES*.ART>...` calls `parse_art_v1`: it reads
  only the manifest and stores each non-empty tile's `tilesiz.y` as
  `tile_height` for matching `decor.toml` rows. It does not read pixels or
  `picanm` for this command. A directory contributes its `*.ART` files sorted;
  explicit files apply in argument order; later sources override duplicate
  picnums. See [docs/cli.md](cli.md#init-catalog).
- `tile-gallery --art <path>` and `tile-gallery --grp <GRP>` call
  `parse_art_v1_tiles` and `decode_tile_rgba` to render a local HTML gallery
  with embedded PNGs, names, sizes and `picanm` animation info. See
  [docs/cli.md](cli.md#tile-gallery).
- `generate` never reads ART files. It reads picnums (and decor
  `tile_height`) from the TOML catalog, so the catalog remains the data
  boundary.

**Gotchas.**

- Index 255 is transparency, not "white" or "black"; alpha is not stored in
  ART.
- Pixels are column-major. Treating the payload as row-major produces
  identifiable transposed art in the gallery.
- Empty `0x0` tiles are legal placeholders and consume no pixel bytes.
- `picanm` `yofs` is a signed byte; it shifts the rendered top of a sprite.
  The shipped `TREE1` tile has `yofs = 1` (`docs/verify.md`), which is why
  decor clearance includes a small margin.
- Loading order matters when two ART files contain the same picnum: later
  files win, matching `artLoadFiles` ascending order for `TILES###.ART`.
- The tool reads only Build ART **version 1**; other versions are rejected
  with a clear error. It does not write or modify ART files.

---

## `PALETTE.DAT` — palette, shade tables, translucency

**What it is.** The 8-bit indexed-colour display palette plus the lookup
tables that make shading and translucency possible. `PALETTE.DAT` is loaded
by `paletteLoadFromDisk` (`source/build/src/palette.cpp:144-287`; called from
`enginePreInit` in `source/build/src/engine.cpp:9263`). The first 768 bytes
are also the palette needed to view ART tiles
(`source/build/doc/buildinf.txt` lines 110-124).

**Layout read by EDuke32** (`palette.cpp:155-237`):

```text
768 bytes       256 RGB triples, R,G,B per entry; each component is 6-bit (0..63)
u16 LE          numshades (must be > 1; 32 is typical, up to 64 in Build docs)
numshades*256   base shade table (palookup 0): row per shade, 256 bytes each
65536 bytes     translucency/blending table (256 x 256 indexed by (a<<8)|b)
[optional]      "MoreBlendTab" (12 bytes), then extra blending tables, then
                u8 log2(number of alpha tables), in 1..7
```

The engine scales each palette component with `k <<= 2`, i.e. multiply by 4
(`palette.cpp:161-165`), so 6-bit 63 becomes 252, not 255. The shade table
maps a palette index to a darker/lighter palette index for each shade level;
the translucency table maps a pair of palette indices to a blended index. The
optional extra-blend section is only read if the next 12 bytes equal
`"MoreBlendTab"` (`palette.cpp:239-282`). EDuke32 also auto-detects the old
LameDuke `PALETTE.DAT` that has no `numshades` field: a file exactly 41600
bytes is treated as 32 shades starting immediately after the 768 palette
bytes (`palette.cpp:174-180`; old/new format note in
`source/build/doc/build2.txt` lines 445-465).

`paletteLoadFromDisk` returns early if the file is missing; the engine later
reports "No palette found." in `enginePostInit` if the main palette or shade
table was not loaded (`source/build/src/engine.cpp:9276-9280`).

**What this tool does.** `tile-gallery` reads the **first 768 bytes only**
through `Palette::parse` in [crates/mapgen/src/gallery.rs](../crates/mapgen/src/gallery.rs):
256 6-bit RGB triples, scaled with `value.wrapping_mul(4)` to match EDuke32,
and treats palette index 255 as transparent. `init-catalog` and `generate`
do not read `PALETTE.DAT` at all.

**Local observation.** The local GRP's `PALETTE.DAT` is 82,690 bytes:
768 palette + 2-byte `numshades` (= 32) + 8,192 shade table + 65,536
translucency = 74,498 bytes, followed by 8,192 trailing bytes that EDuke32's
loader does not consume (there is no `MoreBlendTab` magic there). This page
does not assign a meaning to those trailing bytes. Do not assume every
Duke 3D `PALETTE.DAT` has the same total size; `numshades` is in the file.

**Gotchas.**

- White in the palette is 252, not 255, because of 6-bit scaling by 4.
- Palette entry 255 is reserved for transparency in ART rendering; do not
  display it as an opaque colour.
- The shade table and translucency table are not needed to decode raw ART
  colours, which is why the gallery only reads the first 768 bytes.
- Map sectors, walls and sprites have a `pal` field that selects a palette
  lookup (`palookup`), not a base RGB palette. Those remaps come from
  `PALETTE.DAT` shade tables and `LOOKUP.DAT` (below).

---

## `LOOKUP.DAT` — palette remaps and extra base palettes

**What it is.** An optional Duke-specific file containing palette-number
remaps ("lookup tables") and five extra base palettes (water, slime, DREALMS,
title and ending screen palettes). It is loaded by `G_LoadLookups`
(`source/duke3d/src/common.cpp:944-978`; called from `source/duke3d/src/game.cpp:6303`
and Mapster32's `source/duke3d/src/astub.cpp:10172`). If the file is absent,
`G_LoadLookups` returns quietly.

**Structure** (verified in `source/build/src/palette.cpp:392-420` and
`source/duke3d/src/common.cpp:944-978`):

```text
u8              numlookups
repeat numlookups times:
    u8          palnum (must be < 256 - RESERVEDPALS = 252)
    256 bytes   remap buffer: palette-index -> palette-index translation
then, read by G_LoadLookups:
    5 * 768 bytes   five base palettes in 6-bit R,G,B form; scaled by v << 2
```

`paletteLoadLookupTable` turns each remap into a lookup table with
`paletteMakeLookupTable(palnum, remapbuf, 0, 0, 0, 0)`. `RESERVEDPALS` is 4
and `MAXPALOOKUPS` is 256 (`source/build/include/palette.h:22-30`). The five
base palette blocks are assigned in file order `j = 1..5`, with the on-disk
order swapping the TITLE and REALMS slots: `basepalnum = (j == 3 || j == 4)
? 4 + 3 - j : j` (`common.cpp:960-974`; the base palette enum is in
`source/duke3d/src/common_game.h:83-92`).

**What this tool does.** It ignores `LOOKUP.DAT` completely: no parser, no
flag, and no effect on `generate` or `tile-gallery`.

**Local observation.** The local GRP's `LOOKUP.DAT` is 10,266 bytes:
1 + 25 * (1 + 256) + 5 * 768 = 10,266, with 25 lookup entries. That matches
the `G_LoadLookups` layout (25 remaps followed by five 768-byte base
palettes). This file is not committed or copied by the tool.

**Gotchas.**

- `paletteLoadLookupTable` returns `-1` for a truncated lookup section and
  `-2` for a reserved/invalid `palnum`; `G_LoadLookups` logs an error for
  `-1` and then stops. A missing file is not an error.
- Lookup tables remap palette indices; they are not raw RGB images.
- The `-1`/`-2` return codes and the five trailing base palettes are easy to
  miss if you assume `LOOKUP.DAT` only contains a list of remaps.

---

## `TABLES.DAT` — legacy Build lookup tables

**What it is.** In original Build, `TABLES.DAT` supplied precomputed tables
(sine, arctangent, bitmap font and brightness tables). Its documented layout
is in the comment in `engineLoadTables` (`source/build/src/engine.cpp:8694-8701`):

```text
sintable[2048]       2048 * i16 = 4096 bytes
radarang[640]        640 * i16  = 1280 bytes
textfont[1024]       1024 bytes
smalltextfont[1024]  1024 bytes
britable[1024]       1024 bytes
total                8448 bytes
```

The local GRP's `TABLES.DAT` is exactly 8,448 bytes, matching that layout.

**Engine use today.** At the pinned EDuke32 commit, `engineLoadTables`
(`engine.cpp:8646-8707`) **computes** the tables in memory and does not open
`TABLES.DAT`; the old `kread` lines are commented out. It even checks the
computed `sintable`/`radarang` CRC values and warns if they differ from the
historical originals (`engine.cpp:8675-8685`). The file remains in shipping
GRPs for older engines/tools.

**What this tool does.** Ignores it. There is no parser and no flag.

**Gotcha.** Do not modify or regenerate `TABLES.DAT` expecting EDuke32's
rendering to change; EDuke32 regenerates equivalent tables at startup.

---

## `*.MAP` — Build version 7 levels

**What it is.** A level: one 20-byte header with the player-1 start, followed
by three counted arrays (sectors, walls, sprites). This tool reads and writes
**version 7 only**. The wire format is documented in
`source/build/doc/buildinf.txt` lines 205-390 and implemented by
`engineLoadBoard`/`saveboard` in `source/build/src/engine.cpp` (references in
[docs/verify.md](verify.md)). Our pure reader/writer is
[crates/mapgen/src/mapfile.rs](../crates/mapgen/src/mapfile.rs).

**Layout** (all multi-byte fields little-endian):

```text
i32 LE  version = 7
i32 LE  start x
i32 LE  start y
i32 LE  start z              (stored z; << 8 relative to editor pixels)
i16 LE  start angle          (0..2047; engine masks with 2047 on load)
i16 LE  start sector
u16 LE  num_sectors
num_sectors * 40 bytes       sector records (usectortypev7)
u16 LE  num_walls
num_walls * 32 bytes         wall records (uwalltypev7)
u16 LE  num_sprites
num_sprites * 44 bytes       sprite records (uspritetypev7)
```

Sector, wall and sprite sizes and exact field offsets are tabulated in
[docs/verify.md](verify.md) ("Sector field offsets", "Wall field offsets",
"Sprite field offsets"). Classic version-7 limits are 1024 sectors, 8192
walls and 4096 sprites (`source/build/include/build.h:52-54`, exposed as
`MAX_SECTORS`/`MAX_WALLS`/`MAX_SPRITES` in `mapfile.rs`). Bytes after the
sprite array are ignored on read (`engineLoadBoard` warns and ignores the
trailing suffix); the writer emits none.

Key fields for understanding a map:

- **Sectors** hold ceiling/floor heights and textures, shade/palette/panning,
  visibility, `lotag`/`hitag`/`extra`, and the first wall and wall count of
  the sector's loop.
- **Walls** hold x/y, `point2` (next wall in the same loop), `nextwall`/
  `nextsector` (`-1` if no neighbor), `cstat` bits, `picnum`/`overpicnum`,
  shade/palette, repeat/panning, tags and `extra`.
- **Sprites** hold x/y/z, `cstat`, `picnum`, shade/palette, `clipdist`,
  `blend`, repeat/offset, `sectnum`, `statnum`, angle, owner, velocities,
  tags and `extra`.

Player 1's start is in the **map header**, not an `APLAYER` sprite. The
engine inserts the player sprite at runtime from the header
(`source/duke3d/src/premap.cpp`; see [docs/verify.md](verify.md)). The exit
in generated maps is a `NUKEBUTTON` sprite (picnum 142) in the farthest room.

**What this tool does.**

- `generate`, `generate-room`, `generate-two-rooms` **write** version 7
  `.map` files to `--out`. Every map is validated before it is returned to the
  CLI (`generate --catalog` uses the catalog's textures, sprites, keys and
  secrets). See [docs/cli.md](cli.md#generate).
- `init-catalog --harvest-maps <file-or-dir>` and `--shareware-maps` **read**
  version 7 maps (just the header counts and records; the directories are
  non-recursive and sorted) to derive themes and sprite counts. A map with
  another version is rejected.
- The library tests round-trip real v7 maps when present under the
  git-ignored `fixtures/local/`, and compare deterministic goldens for the
  hand-built rooms.

**Gotchas.**

- The version word is `i32` `7`; the file is **not** map-text format. Do not
  expect Mapster32's text dump or an older/newer version to load.
- Angles are 0..2047 (the engine masks with `2047`); generated maps store a
  canonical angle.
- Z coordinates are stored with the `<< 8` duke/editor scale (see
  `docs/verify.md` and `docs/decisions.md`), not Ken's old `<< 4` note in
  `buildinf.txt`.
- A sector loop must be clockwise and portals must have reciprocal
  `nextwall`/`nextsector` pairs (confirmed in `docs/verify.md`); the validator
  checks these before a map is returned.
- The tool does **not** edit `USER.CON`'s `definelevelname` list. A generated
  `.MAP` is a standalone level file; load it with EDuke32's `-map` option,
  Mapster32, or place it in a map directory/search path of your choice.

---

## `.CON` files — Duke 3D's scripting language

**What they are.** The `CON` script files (game scripts written in the CON language) define actors, actions,
states, sounds, music, level tables, game variables and tunables. Stock files
are `GAME.CON` (main script), `DEFS.CON` (labels/tile numbers, sound/music/
level definitions) and `USER.CON` (tunables and per-game settings). They are
usually inside the GRP, and a release may also ship loose copies or extra
CON files next to the GRP.

EDuke32's default CON is `EDUKE.CON` if present, otherwise `GAME.CON`
(`source/duke3d/src/common.cpp:34, 38, 104-132`). On the command line `-x`
loads a custom CON script and `-mx` includes an additional CON module
(`source/duke3d/src/cmdline.cpp:58, 82`; `G_AddConModule` in
`common.cpp:904-906`). The CON compiler/parser lives in
`source/duke3d/src/gamedef.cpp`.

### How `include` works in the engine

`include <file>` (and its alias `#include`) is a keyword (`gamedef.cpp:389,
595`). The `CON_INCLUDE`/`CON_INCLUDEOPTIONAL` case (`gamedef.cpp:3050-3067`)
reads the next token as a filename and calls `C_Include` (`gamedef.cpp:2033-2070`).
`C_Include`:

1. opens the file through Build's virtual file system (`kopen4loadfrommod`),
   so the included file can come from a GRP or from a loose search-path file;
2. appends its text into the current compilation, saving and restoring the
   current script filename and line number so errors still point at the
   right file;
3. is **recursive** and happens at the point of the `include` statement.

Related keywords are `includeoptional` (missing file is skipped rather than an
error; `gamedef.cpp:3050, 3064`) and `includedefault` (includes the default
CON, `G_DefaultConFile()`, `gamedef.cpp:3067-3069`). A missing normal
`include` increments the CON error count
(`gamedef.cpp:2046-2051`). Module files added with `-mx` are included after
the main script (`gamedef.cpp:6740-6745`).

**This tool does not follow includes.** The CON reader in
[crates/mapgen/src/catalog/con.rs](../crates/mapgen/src/catalog/con.rs)
recognizes `include`, `#include`, `includedefault` and `includeoptional` and
emits a warning naming the included file (if any), then continues with the
next token. Pass each needed file explicitly with repeated `--con` flags. See
[docs/cli.md](cli.md#con-defines).

### `define`

A `define NAME VALUE` directive adds a numeric label to the engine's label
table (`CON_DEFINE` in `gamedef.cpp:2876-2913`). Redefining an existing name
warns and keeps the old value (`gamedef.cpp:2886-2905`). The engine reads the
value as one label reference or numeric literal with `C_GetNextValue`
(`gamedef.cpp:1793-1875`; hex literals are supported there). This tool
deliberately does only what catalog drafting needs:

- values must be decimal integers or another `define` name (the tool does not
  evaluate expressions or hex);
- expressions such as `1+2` or `A+B` are rejected with the file and line;
- all `--con` files form **one define pool**, independent of `--con` order:
  every raw define from every file is collected first, then resolved in
  repeated passes (so chains and references can cross files), and only then
  are actors read with the combined table;
- a name defined more than once keeps the first definition in `--con`
  command-line order (then earlier line); a conflicting redefinition warns,
  the same value is quiet;
- define cycles (including across files) are errors naming every file and
  line in the cycle.

### `actor` vs `useractor`

Both forms declare an executable actor block (`gamedef.cpp:3195-3285`).
The header shape is:

```text
useractor <type> <tile> [strength] [action] [move] [flags...]
actor      <tile> [strength] [action] [move] [flags...]
... body ...
enda
```

- `actor <tile> ...` is the classic form. It does **not** set the engine's
  bad-guy flags.
- `useractor <type> <tile> ...` first reads `<type>` as a define value
  (`C_GetNextValue(LABEL_DEFINE)`); look at `gamedef.cpp:3208-3230`.
  `type` must be 0, 1, 2, or those values with 4 added (`"doesn't move"`).
  Bit 0 or bit 1 sets `SFLAG_BADGUY`; bit 1 also sets
  `SFLAG_BADGUYSTAYPUT`; 3 and 7 are invalid (`gamedef.cpp:3229-3265`;
  `actors.h` `uactortypes_t`: `notenemy = 0`, `enemy = 1`,
  `enemystayput = 2`). Only `useractor` with a bad-guy bit is an enemy.
- The tile token is read through the define table
  (`C_GetNextValue(LABEL_ACTOR)`, `gamedef.cpp:3244`), so it may be a
  `names.h` name, a CON `define` name, or a literal number.
- The first header value that resolves is strength; a `strength <value>`
  command inside the body overrides it. `ends` ends a state; `enda` ends the
  actor.
- `eventloadactor` has the same header shape but does not set bad-guy flags
  (`gamedef.cpp:3195-3260`).

**What this tool does with actor blocks.** `init-catalog --con` is not a CON
interpreter. It scans for `actor`/`useractor` headers and `define`s and
extracts only what a draft catalog needs:

- only `useractor` types with bad-guy bits (`enemy`/`enemystayput`, values
  1, 2, 5, 6) become `enemies.toml` rows; classic `actor` is parsed but is
  **not** an enemy signal;
- `eventloadactor` is skipped;
- strength is the first positional value that resolves, overridden by a
  `strength` command in the body;
- actor tile tokens may be `names.h` names, CON `define` names, or decimal
  picnums.

**CON-defined tile names (PR #15 fix).** The engine resolves an actor header
tile through the CON define table, so a CON file can name a tile even when
`names.h` does not name that picnum. For example, in the local loose
`DEFS.CON` (line 751), `define ONFIRE 5152` gives `actor ONFIRE ...` (in
`FLAMETHROWER.CON` line 53) a tile. The tool now does the same:

- a CON define name used as an actor tile whose picnum has no `names.h` owner
  becomes the catalog tile name and is cached in `names.resolved.toml` with
  `source = "con:<file>:<line>"`;
- a bare decimal tile with no name at all gets its normalized decimal
  spelling as the name;
- if a `names.h` name already owns that picnum, the `names.h` name wins (and
  a conflicting CON value warns);
- two CON defines naming the same picnum with no `names.h` owner warn; the
  first actor in `--con` order names it.

This is also recorded in [docs/decisions.md](decisions.md) and
[docs/catalog-schema.md](catalog-schema.md).

**Gotchas.**

- This tool's keyword matching is ASCII case-insensitive, while the engine's
  keyword hash uses case-sensitive lowercase spellings (`docs/verify.md`,
  `docs/decisions.md`). Do not assume every CON language construct is parsed;
  the tool intentionally only extracts defines and actor headers.
- `include` is not resolved. If `GAME.CON` includes `DEFS.CON`, `USER.CON` or
  World Tour extra CONs, pass all of them with separate `--con` flags.
- Expressions in `define` values are rejected by this tool, even though
  EDuke32's CON evaluator accepts them.
- Strength/tier extraction in a draft catalog is a heuristic draft; review
  `enemies.toml` and set `reviewed = true` only after checking.

### World Tour and the extra CON files

World Tour-related differences that can be verified from the pinned source
and the local files:

- EDuke32 defines `WORLDTOUR` as `(DUKE && g_scriptVersion >= 16)`
  (`source/duke3d/src/duke3d.h:50-55`). `g_scriptVersion` is inferred while
  parsing the `gamestartup` command: if the 30th/31st parameter extends past
  the older fixed lists, the parser selects version 16
  (`source/duke3d/src/gamedef.cpp:6303-6330`). Many World Tour behaviours are
  gated by that macro in the source.
- `grpscan.cpp` has an internal entry `"Duke Nukem 3D: Atomic Edition (WT)"`
  (`DUKEWT_CRC`, size 44,356,548) alongside the Atomic Edition entry
  (`grpscan.cpp:42-47`; `grpscan.h:37`). The local GRP's size is 44,356,548,
  so size alone cannot distinguish the two; the WT identification comes from
  the CRC/`grpinfo` path in EDuke32.
- The local loose directory has six CON files:
  `GAME.CON`, `DEFS.CON`, `USER.CON`, `FLAMETHROWER.CON`,
  `FIREFLYTROOPER.CON`, `EPISODE5BOSS.CON`. Its loose `GAME.CON` includes
  `DEFS.CON` and `USER.CON` at lines 28-29 and the three extra files at lines
  9082-9084 (`include FLAMETHROWER.CON`, `include FIREFLYTROOPER.CON`,
  `include EPISODE5BOSS.CON`). Its loose `USER.CON` has a 31-value
  `gamestartup` (lines 117-126), which the parser above treats as script
  version 16 (World Tour).
- Those extra files add actor scripts and defines: local `DEFS.CON` lines
  744-762 define tiles such as `FLAMETHROWERSPRITE` 5134, `ONFIRE` 5152,
  `FIREFLY` 5180 and `BOSS5` 5310; `FLAMETHROWER.CON`,
  `FIREFLYTROOPER.CON` and `EPISODE5BOSS.CON` contain `actor` blocks using
  those names. The pinned `names.h` also names many of these tiles
  (`FLAMETHROWERSPRITE` at line 759, `ONFIRE` at 766, `FIREFLY` at 770,
  `BOSS5` at 774), but older/retail `names.h` files may not; see
  [docs/verify.md](verify.md) for the older/World Tour `names.h` count check
  (748 defines versus 772 in the pinned checkout).
- The local loose `USER.CON` references `.ogg` files for music and sounds
  (for example `music ... .ogg` at lines 463-478 and
  `definesound ... .ogg` from line 518). The GRP itself still reports 331
  `.VOC` and 42 `.MID` entries. EDuke32 supports `.ogg`/`.flac` replacement
  audio when built with the codecs (`S_OpenAudio`/`S_TryExtensionReplacements`,
  `source/duke3d/src/common.cpp:988-1100`; `sounds.cpp:559-569`), falling back
  to the original filename.
- The loose `GAME.CON`/`DEFS.CON`/`USER.CON` are **not** byte-identical to
  the copies inside the local GRP (the loose files are larger and the loose
  `GAME.CON` has the World Tour includes). Do not assume a tool or engine is
  loading whichever copy you expect; this repo's `--con` flags take explicit
  paths.

**Not verified:** the exact retail/World Tour provenance of the local loose
files beyond their contents and the source behaviour above; whether a
specific EDuke32 build enables the optional audio codecs; and the meaning of
the local `DUKE3D.BIN`/`D3DTIMBR.TMB` entries. Those are not guessed here.

---

## `names.h` — the name table (not in the GRP)

**What it is.** `names.h` is a C header in **EDuke32's source tree**
(`source/duke3d/src/names.h` at the pinned checkout), not a Duke 3D game data
file. It is not shipped inside `DUKE3D.GRP`. The engine compiles its
`#define` constants into the executable and also has a runtime name-to-tile
mapping (`source/duke3d/src/dnames.cpp`) for the same names. The pinned
checkout has 772 `#define NAME <decimal>` lines with no duplicates and a
largest picnum of 6143 (`docs/verify.md`).

**Format accepted by this tool** (`catalog/names.rs`):
`#define NAME <decimal>` lines, `//` line comments, a leading or multiline
`/* */` block comment, and blank lines. Hex numbers, expressions, block
comments on a `#define` line, extra tokens, other `#` directives, duplicate
names, and picnums outside `0..30720` (`MAXTILES`) are errors. `names.h` has
no `#include` and no other preprocessor directives in the pinned file.

**Why CON defines can name tiles too.** In EDuke32, `define` adds a numeric
label (`LABEL_DEFINE`) to the script label table, and an `actor`/`useractor`
header reads its tile token through that table
(`C_GetNextValue(LABEL_ACTOR)`/`(LABEL_DEFINE)`, `gamedef.cpp:3244` and
`CON_DEFINE` at `2876`). Therefore a CON file can assign a tile number to a
name that `names.h` does not contain and use it in an actor header. This tool
mirrors that behaviour for `init-catalog --con`: CON-only actor tile names
are accepted, cached in `names.resolved.toml` with `con:<file>:<line>`
provenance, and are valid catalog sprite names. That behaviour was added in
PR #15 (see [docs/decisions.md](decisions.md)).

**What this tool does.**

- `init-catalog --names-h <path>` parses `names.h` (required) and writes all
  names to `names.resolved.toml`, plus CON-only actor tile names from
  `--con`.
- `generate --names-h <path>` resolves symbolic sprite names from it; if the
  catalog also has `names.resolved.toml`, `names.h` wins same-name conflicts
  and the cache fills names absent from `names.h` (for example CON-defined
  actor tile names from an older `names.h`).
- `tile-gallery --names-h <path>` accepts either `names.h` or a
  `names.resolved.toml` `[[name]]` table and labels tiles with every name
  mapping to their picnum. With `--catalog` and no explicit `--names-h`, the
  catalog cache is used.
- `generate` without `--catalog` does not read `names.h`; it uses the built-in
  verified fixture.

**Gotchas.**

- `names.h` is not in the GRP and is not part of the game installation's
  required runtime files. Use the matching engine source checkout, or the
  catalog's `names.resolved.toml` cache, or your own generated cache.
- Line numbers in `names.h` differ between versions; `source = "names.h:..."`
  is provenance metadata, not a lookup key.
- Older/retail/World Tour `names.h` files can be smaller than the pinned
  checkout. Do not turn a missing `names.h` name into a guessed picnum; use a
  CON define (cached by `init-catalog`) or review the tile manually.
- `names.resolved.toml` and `names.h` are two different formats. The catalog
  loader treats them as alternatives. `init-catalog --names-h` and
  `generate --names-h` expect the `#define` text format, while
  `tile-gallery --names-h` accepts either; `names.resolved.toml` is TOML with
  `[[name]]` rows.

---

## Sounds, music, demos, saves, configuration, and EDuke32 extras

The following files are part of a typical installation or EDuke32 setup, but
this tool does not read or write any of them. They are documented here so the
file listing and the "ignored" column in the overview make sense.

### Sound effects: `*.VOC`, `*.WAV`, `*.OGG`, `*.FLAC`

- **`*.VOC`** is Creative Voice File audio. `MV_PlayVOC` checks the 19-byte
  magic `"Creative Voice File"` and reads the block start offset from the
  little-endian `u16` at offset `0x14`; blocks are walked by
  `MV_GetNextVOCBlock` (`source/audiolib/src/formats.cpp:56-260`), which
  handles 8-bit or 16-bit, mono or stereo data (format checks at lines
  `221-229`; `MV_PlayVOC` at `446-464`). Most stock sounds in the local GRP
  are `.VOC` (331 entries).
- **`*.WAV`** is RIFF/WAVE PCM. `MV_PlayWAV` checks `"RIFF"`, `"WAVE"`,
  `"fmt "` and `"data"`, requires `wFormatTag == 1` (PCM), 1 or 2 channels,
  and 8 or 16 bits per sample (`formats.cpp` `MV_PlayWAV` at lines
  `350-410`). The local GRP had no `.WAV` files.
- **`*.OGG`/`*.FLAC`** are supported as replacement audio when EDuke32 is
  built with the relevant codecs. `S_OpenAudio` tries `.flac`/`.ogg`
  replacements for a CON-declared filename, including `name.ext` ->
  `name_ext.flac`/`.ogg` and `name.mid` -> `name.flac`/`.ogg`, plus
  `music/<grpstem>/` and `music/` locations (`source/duke3d/src/common.cpp:988-1100`;
  `S_DefineAudioIfSupported` at `source/duke3d/src/sounds.cpp:559-569`).
- CON declares sound effects with `definesound NAME file ...`
  (`CON_DEFINESOUND`, `source/duke3d/src/gamedef.cpp:216, 6019+`;
  `S_DefineSound` in `sounds.cpp`). `S_LoadSound` loads the declared file via
  `S_OpenAudio` (`sounds.cpp:516-536`).

This tool ignores all audio files and does not parse `definesound`.

### Music: `*.MID`

`*.MID` are Standard MIDI Files. EDuke32's MIDI player checks the
`MThd` header signature (`MIDI_HEADER_SIGNATURE 0x6468544d`, `"MThd"`),
reads the header size, format, track count and division, then walks `MTrk`
track chunks (`source/audiolib/src/midi.cpp:697-750`;
`source/audiolib/src/_midi.h:40-41`). CON `music <volume> <file> ...`
directives list the tracks for each episode (`CON_MUSIC`,
`source/duke3d/src/gamedef.cpp:415, 3000-3020`); `USER.CON` lines 463-478 in
the local loose files list `.ogg` names. The local GRP contains 42 `.MID`
entries. This tool ignores music.

### Demos: `*.DMO`, `*.EDM`

- Classic Duke 3D `.DMO` recordings are present in the local GRP as
  `DEMO1.DMO`, `DEMO2.DMO`, `DEMO3.DMO`. The pinned **Duke3D** source does
  not reference `.dmo`; its demo filename format is
  `edemo%03d.edm` (`source/duke3d/src/demo.h:30`, `MAXDEMOS` 1000) and
  `-d [file.edm or #]` selects a demo (`cmdline.cpp:51`). `.dmo` references
  in this checkout are in Shadow Warrior (`source/sw/src/demo.cpp`), not
  Duke3D. Treat the `.DMO` files as legacy data; the tool ignores them.
- EDuke32 demos use the same `savehead_t` snapshot container as save games
  (`demo.cpp:79-128`; `savegame.cpp` `sv_loadheader`/`sv_loadsnapshot`).
  `G_OpenDemoRead` opens the `.EDM`, calls `sv_loadsnapshot` with a negative
  spot index, and reads recording/diff/compression flags from the header.

### Save games: `*.ESV`

Save games are named `save0000.esv` style (`source/duke3d/src/savegame.cpp:213,
871`). They start with the packed `savehead_t` from
`source/duke3d/src/savegame.h:31-73`:

- `char headerstr[11]` = `"E32SAVEGAME"` (`savegame.cpp:1725, 1838`);
- major/minor version (`SV_MAJOR_VER` 1, `SV_MINOR_VER` 7, `savegame.h:34-35`),
  pointer size (`ptrsize`, high bit marks an autosave), `bytever` and
  `userbytever`, a two-byte filler, and `health`;
- compression flags (`comprthres`, `recdiffsp`, `diffcompress`,
  `synccompress`), record count, snapshot size;
- display name, player count, volume/level/skill, board filename and script
  filename.

After the header is a 4-byte offset to an optional LZ4-compressed 320x200
screenshot and then the save snapshot (`savegame.cpp:1781-1800, 1827-1915`;
`G_LoadSaveHeaderNew` at 300-350). `sv_loadheader` rejects a wrong header,
version, pointer size or script name. This tool ignores save files.

### Configuration: `DUKE3D.CFG`, `eduke32.cfg`, `mapster32.cfg`, `settings.cfg`, `autoexec.cfg`

- The classic game's configuration file is commonly called `DUKE3D.CFG`.
  The pinned EDuke32 source contains **no reference to that literal
  filename**. EDuke32's setup filename is `APPBASENAME ".cfg"` with
  `APPBASENAME` defaulting to `"eduke32"` (`source/duke3d/src/common_game.h:28-30`;
  `gamedefs.h:38`), giving `eduke32.cfg`. `-cfg [file.cfg]` selects an
  alternate (`cmdline.cpp:45, 263`). Mapster32 uses `mapster32.cfg`
  (`source/duke3d/src/mapster32.h:25`).
- The setup/config format is INI-like text: `[Section]` headers and
  `entry = value` lines, parsed and written by `SCRIPT_Load`/`SCRIPT_Save`
  (`source/mact/src/scriplib.cpp:447-507`). `config.cpp` reads sections such
  as `Screen Setup`, `Setup`, `Controls`, `Comm Setup`, and `Misc`
  (`source/duke3d/src/config.cpp:693-820`).
- EDuke32 also reads a separate key-bind/alias script:
  `settings.cfg` (or `<cfgname>_settings.cfg`), written by
  `CONFIG_WriteSettings` (`config.cpp:823-858`) as an OSD command script
  (`unbindall`, `bind ...`). `autoexec.cfg` is executed at startup
  (`source/duke3d/src/game.cpp:6913`); Mapster32 uses `m32_autoexec.cfg`
  (`source/build/src/build.cpp:821`) and `m32_settings.cfg`
  (`source/build/src/config.cpp:316-348`).

This tool ignores all configuration files. In particular, passing a `.CON`
or `.map` to this tool is unrelated to EDuke32's own `-cfg`/`-x` flags.

### EDuke32 `.def` files (`duke3d.def`)

`.def` is Build/EDuke32's definitions file, not the same as a CON script.
The default for Duke3D is `duke3d.def` (`source/duke3d/src/common.cpp:37`);
`-h [file.def]` loads an alternate and `-mh [file.def]` includes an extra
definitions module (`source/duke3d/src/cmdline.cpp:53-57, 823-827`), and the
`DUKE3DDEF` environment variable can override the path
(`common.cpp:462-470`). It is loaded after CON compilation
(`source/duke3d/src/game.cpp:6827`). The parser is
`source/build/src/defs.cpp` (`loaddefinitionsfile` at line 3914;
`defsparser`); its token table includes `include`/`includedefault`,
`define`, `definetexture`, `defineskybox`, `definetint`, `definemodel`,
`definemodelanim`, `definemodelskin`, `definevoxel`, `undefinetile`,
`tilefromtexture`, `animtilerange`, `makepalookup`, `highpalookup`,
`basepalette`, `palookup`, `blendtable`, `mapinfo`, `globalflags`, and more
(`defs.cpp:24-136, 404-495`). It is used for high-resolution textures, 3D
models, voxels, palette overrides, tile animations, map metadata and similar
client-side enhancements. This tool does not read `.def` files.

### `.grpinfo` GRP metadata files

A `.grpinfo` file is a small text database, loaded from `*.grpinfo` in the
base directory by EDuke32's GRP scanner (`source/duke3d/src/grpscan.cpp:247-250`;
`LoadList` at lines 82-210). Each entry has the shape (token list at
`grpscan.cpp:131-160`):

```text
grpinfo {
    name       "..."
    scriptname "..."     # CON script to load (e.g. addon)
    defname    "..."     # definitions file
    rtsname    "..."
    crc        <number>  # CRC32 of the GRP
    size       <number>
    dependency <number>  # base GRP CRC dependency
    flags      <symbol>  # game type flags, masked by GAMEFLAGMASK
}
```

The scanner matches a GRP by CRC and size (`FindGrpInfo`,
`grpscan.cpp:360-368`) and `G_LoadGroups` applies the matched
`scriptname`/`defname`/`rtsname` and game flags (`source/duke3d/src/common.cpp:425-443`).
The internal `internalgrpfiles[]` table in `grpscan.cpp:41-77` is the
built-in equivalent (it includes the World Tour entry noted above). This tool
does not read `.grpinfo`; it only parses the GRP directory bytes itself.

### Other files seen in a GRP

- `*.ANM` are Build/Duke intro animations. EDuke32 plays them by name with
  `Anim_Play` (for example the intro sequences in
  `source/duke3d/src/screens.cpp:1558, 1735, 1938-2104`; animation handling in
  `source/duke3d/src/anim.cpp`). The local GRP has 11 `.ANM` files. This
  tool ignores them.
- The local GRP also had `DUKE3D.BIN` (4000 bytes) and `D3DTIMBR.TMB`
  (3328 bytes). Their meaning and format were **not** verified from the
  pinned source in this pass; this tool ignores them and this page does not
  guess what they contain.

---

## Copyright and local-only outputs

Consistent with the README and [docs/needs-human-check.md](needs-human-check.md):

- Never commit `DUKE3D.GRP`, `TILES*.ART`, `PALETTE.DAT`, official or
  extracted `.MAP` files, game sounds/music, or other game data.
- `tile-gallery` writes an HTML file containing decoded game art from your
  own files. It is for **local use only**. The default path is under the
  git-ignored `out/`, and `*.gallery.html` is also ignored by
  [.gitignore](../.gitignore); do not commit or redistribute the HTML either.
- `generate`, `generate-room`, `generate-two-rooms`, and `init-catalog` write
  only tool output (maps or TOML catalogs). `init-catalog --art` and
  `--harvest-maps`/`--shareware-maps` read user-supplied files without
  copying their bytes into the repository.
- The `vendor-ref/` EDuke32 checkout is git-ignored and is a read-only
  reference, not part of the build; recreate it with
  [scripts/init-vendor-ref.sh](../scripts/init-vendor-ref.sh).
- This is an unofficial fan tool, not affiliated with or endorsed by
  Gearbox, 3D Realms, or Apogee; Duke Nukem 3D is a trademark of its
  respective owners. See [README.md](../README.md) for the full disclaimer
  and [SPEC.md](../SPEC.md) for the project's data/licensing rules.

For the complete list of commands and flags, see [docs/cli.md](cli.md).
For how to review drafted catalogs and playtest maps, see
[docs/needs-human-check.md](needs-human-check.md).
