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

## Two rooms and a corridor (milestone 2)

Same GRP folder and the same `-j` rule as above. Do not use `-g`. There is no seed.

### Generate

From the repo root:

```sh
cargo run -p cli -- generate-two-rooms --out out/two_rooms.map
```

That writes a version 7 map: sector 0 is an 8-tile start room, sector 1 is a 4-tile by 2-tile corridor, sector 2 is the far 8-tile room. No sprites. The header start is the center of sector 0, angle 0, facing the corridor. `out/` is git-ignored.

### Load in EDuke32

```sh
/home/miguel/code/duke3d_proc_mapper/vendor-ref/eduke32/eduke32 \
  -j /home/miguel/games/duke3d \
  -map /home/miguel/code/duke3d_proc_mapper/out/two_rooms.map
```

Checklist:

- [ ] The process starts and loads the map (no "invalid version" / "bad player start point").
- [ ] The view starts in the first room, standing, facing the doorway, not in the void.
- [ ] Walking through the doorway enters the corridor, and walking on enters the far room. Coming back works too.
- [ ] The corridor walls block movement. The player is not pushed out at the doorway.
- [ ] No see-through walls: solid walls do not show the void, and the doorway is an opening into the next sector, not a masked hole.
- [ ] The floor does not damage the player. Ceiling height matches the milestone 1 room (64 pixels). Note if a jump hits it.

### Open in Mapster32

```sh
/home/miguel/code/duke3d_proc_mapper/vendor-ref/eduke32/mapster32 \
  -j /home/miguel/games/duke3d \
  /home/miguel/code/duke3d_proc_mapper/out/two_rooms.map
```

Checklist:

- [ ] The map opens with no corruption dialog.
- [ ] 2D view shows two rectangles and a corridor between them. Each room wall at the join is three segments (left, portal, right). The corridor is four walls.
- [ ] Red walls are only the two doorway pairs (four walls). No unexpected red walls. Solid walls are white, not red.
- [ ] The player start arrow is in the middle of the first room, facing +X (angle 0), toward the corridor.
- [ ] Sector and wall lotag and hitag are 0. No sprites.
- [ ] Wall, floor, and ceiling picnum are 626 (`BRICK`). If that tile looks wrong, record a replacement; do not guess one in code.
