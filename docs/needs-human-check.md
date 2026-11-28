# Needs a human

Things this milestone cannot confirm without the game. The map is deterministic: there is no seed.

## Generate

From the repo root (`/home/miguel/code/duke3d_proc_mapper`):

```sh
cargo run -p cli -- generate-room --out out/room.map
```

That writes a version 7 map with one square sector, no sprites, and player 1's start in the header. `out/` is git-ignored.

## Load in EDuke32

Binary: `vendor-ref/eduke32/eduke32`.
GRP: `/home/miguel/games/duke3d/DUKE3D.GRP` (folder passed with `-j`).

```sh
/home/miguel/code/duke3d_proc_mapper/vendor-ref/eduke32/eduke32 \
  -j /home/miguel/games/duke3d \
  -map /home/miguel/code/duke3d_proc_mapper/out/room.map
```

`-j` adds the GRP's folder to EDuke32's search list so it finds `DUKE3D.GRP` as the base game; `-map` loads our file. Do not use `-g` for the base GRP: it only adds extra game data, and on its own EDuke32 reports "Found no recognized game data!" (seen on the NAS, 2026-11-28). Flags are in `source/duke3d/src/cmdline.cpp`. If the GRP is missing, the game will not start; that is an environment gap, not a map-format failure. The game needs a real display: with SDL's dummy video driver it stalls during the game-data search, so this check cannot run headless.

Checklist:

- [ ] The process starts and loads the map (no "invalid version" / "bad player start point").
- [ ] The view is inside the room, not in the void.
- [ ] The player is standing on the floor, not crushed into the ceiling and not falling through it.
- [ ] Turning and walking stay inside the room. Walls block movement.
- [ ] The floor does not damage the player and does not take the pistol away.
- [ ] The ceiling is close (editor-default 64-pixel room). Note if a jump hits it. That height is intentional for this milestone; say if it is unplayable.

## Open in Mapster32

Binary: `vendor-ref/eduke32/mapster32`. A bare `.map` argument is the board (`source/duke3d/src/astub.cpp`).

```sh
/home/miguel/code/duke3d_proc_mapper/vendor-ref/eduke32/mapster32 \
  -j /home/miguel/games/duke3d \
  /home/miguel/code/duke3d_proc_mapper/out/room.map
```

Checklist:

- [ ] The map opens with no corruption dialog.
- [ ] 2D view shows one clockwise rectangle, four walls, no red walls, no sprites.
- [ ] The player start arrow is in the middle of the room, facing +X (angle 0).
- [ ] Sector lotag and hitag are 0. Wall lotag and hitag are 0.
- [ ] Wall, floor, and ceiling picnum are 626 (`BRICK` in `names.h`). In the tile selector, confirm that tile looks like a surface and not a garbage sprite. If it looks wrong, record the tile that should replace it; do not guess a replacement in code.
- [ ] `overpicnum` 0 on the walls is the unused masked texture, not a missing wall texture. Confirm the walls still draw.
