# The harness: how the port is compared with the original

The original is `ref/doomgeneric` (doomgeneric, a portable build of the Doom
engine, GPL-2.0), with the small harness hooks listed in `ref/PATCHES.md`.
`ref/harness/dg_harness.c` wraps it as `ref/build/doomref`. The port's
`doomrs-harness` binary must take the same command line, read the same
scripts and write byte-for-byte the same trace.

**`ref/harness/dg_harness.c` is the definition.** This page explains it;
where they disagree, the C file wins. Build and run the reference yourself
(`sh ref/build.sh`) and diff its traces against yours.

## Command line

    doomrs-harness <wad-dir> <script> <out>

* `<wad-dir>` holds the IWADs (`ref/wads`: `freedoom1.wad`, `freedoom2.wad`).
* `<script>` is a harness script (below).
* `<out>` is where the trace is written. Write nothing else there.
* Exit code 3 means "this mode is not implemented yet". The checks then
  report the case as skipped (suite) or not matching (differential).
* Every case runs in a fresh, empty working directory. The game may write
  its config file and savegames there (`./.savegame/`), as doomgeneric does.
* The reference also accepts `--full FILE` before `<wad-dir>`: it writes
  the full text behind every hash (state dumps, level sections) and the raw
  pixels of every frame or view to FILE. Implementing `--full` in the port
  is optional and makes debugging much easier.

## Scripts

Text, one instruction per line. Line 1 is exactly `doomrs-script 1`. Blank
lines and lines starting with `#` are ignored.

| line | meaning |
|---|---|
| `mode M` | one of `game sim level view math wad patch texture` |
| `iwad NAME` | the IWAD, a file name in `<wad-dir>` |
| `arg A` | one command-line argument for the game (`-warp`, `1`, `-skill`, `4`, `-nomonsters`, `-fast`, `-respawn`, …), in order |
| `tics N` | `game`/`sim`: how many top-level ticks to run |
| `key T down\|up K` | `game`: a key event that becomes available at tick T; K is a Doom key code (`doomkeys.h`) |
| `call T exit\|secretexit` | `game`: at the start of tick T, if `gamestate == GS_LEVEL` and `gameaction == ga_nothing`, call `G_ExitLevel()` / `G_SecretExitLevel()` and write `C T exit\|secretexit` |
| `cmd M fwd side turn buttons` | `sim`: the ticcmd for game tic M (forwardmove, sidemove, angleturn, buttons). Tics without a `cmd` line are all zero |
| anything else | an operation of the `view`/`math`/`wad`/`patch`/`texture` modes, in order |

`ref/gen.py <profile> <seed> <count> <dir>` writes the scripts the checks
use. Read it to see what each profile exercises.

## The trace

Line 1 is `doomrs-trace 1 <mode>`. The last line is
`END <done|quit|error> frames=<F> tick=<T>`: `done` when the script ran to
the end, `quit` when the game called `I_Quit` (the player confirmed Quit),
`error` when it exited any other way (`I_Error`). F counts presented
frames, T is the last top-level tick started.

All hashes are FNV-1a 64-bit (offset `0xcbf29ce484222325`, prime
`0x100000001b3`), printed as 16 lowercase hex digits
(`doomrs::trace::Fnv64`).

### game mode: frame by frame

The game starts as doomgeneric does: `doomgeneric_Create(argv)` (where
`argv` is `doomref -iwad <wad-dir>/<iwad>` followed by the `arg`s), which
runs `D_DoomMain`, including the first `doomgeneric_Tick`. Then for
k = 1..`tics`: the virtual clock moves to at least `1000 + floor(k*1000/35)`
ms, the keys of tick k become available, `call`s for tick k run, and
`doomgeneric_Tick()` runs.

* **Clock.** `DG_GetTicksMs` returns a virtual clock that starts at 1000 ms
  and only moves when the game calls `DG_SleepMs(ms)` (it adds ms) or when
  the loop above moves it forward. So wipes, `TryRunTics` catch-up and every
  other timing behaviour are exactly reproducible.
* **Keys.** `DG_GetKey` returns the available key events one per call, in
  script order. (Note doomgeneric's `I_GetEvent` stops reading after a
  key-up.)
* **Frames.** Every `DG_DrawFrame` (every `I_FinishUpdate`) writes
  `F <frame#> <tick> <hash>`: the hash of the 320×200 screen as RGB triples,
  row-major from the top-left, each pixel the gamma-corrected palette colour
  (`gammatable[usegamma][PLAYPAL byte]`) last passed to `I_SetPalette`.
* **Sound.** The sound device logs every call, in order with the frames:
  * `S start <name> <channel> <vol> <sep>`, `S param <channel> <vol> <sep>`,
    `S stop <channel>` (name is `sfxinfo->name`, e.g. `pistol`);
  * a started sound is playing while the clock is below
    `start + floor(samples*1000/rate)`, where `rate` (u16 at byte 2) and
    `samples` (u32 at byte 4) come from its `DS<name>` lump; a missing or
    shorter-than-8-byte lump plays for 0 ms;
  * music: `M volume <v>`, `M register <len> <hash of the MUS lump>`,
    `M unregister`, `M play <looping 0|1>`, `M stop`, `M pause`, `M resume`.
* **Quit.** When the game calls `I_Quit` the run ends (`END quit`).

### sim mode: tic by tic

Same start and loop as `game`, but `G_BuildTiccmd` is overridden: the
ticcmd for game tic M has forwardmove/sidemove/angleturn/buttons from the
script and chatchar 0. After every `G_Ticker` while `gamestate == GS_LEVEL`
it writes `T <gametic> <leveltime> <hash of the state dump>`. Sound lines
appear as in `game` mode; F lines do not.

The **state dump** (`dump_state` in dg_harness.c) is text: globals
(gamestate, leveltime, prndindex, rndindex, totals, episode, map, skill),
the console player's fields, every thinker in thinker-list order (mobjs with
every field that a tic can change, ceilings, doors, floors, plats, lights;
references to other thinkers are their index in the list, -1 for none),
and every sector, line, side, active switch button and sector thing list.
The port must keep thinkers in the same order as the original, since the
order decides the random numbers each one draws anyway.

Sound and music lines are written in every mode that starts the game
(`game`, `sim`, `level`, `view`), including those from startup.

### level mode

Start the game (as `game`, with no extra ticks) and write one line per
section of the level `P_SetupLevel` built: `vertexes sectors sides lines
segs subsectors nodes blockmap` as `<section> <count> <hash>`, `reject
<bytes> <hash>`, then `state <hash>` (the state dump above).

### view mode

Start the game, then for each `view ss angle size detail extralight
fixedcolormap` line: take subsector `ss mod numsubsectors`, put the player
at the average of its segs' first vertices (sum as 64-bit, divided with
truncation), z on the sector floor, `viewz = z + 41.0` (clamped to
4.0 below the ceiling), the given angle, extralight and fixedcolormap;
`R_SetViewSize(size, detail)`, `R_ExecuteSetViewSize()`, clear the screen
to index 0, `R_RenderPlayerView`. Write `V <n> <x> <y> <hash of the 64000
palette indices>`.

### math, wad, patch, texture modes

These test pieces of the engine without starting a game.

* `math`: `fixedmul a b`, `fixeddiv a b`, `pointtoangle x1 y1 x2 y2`
  (`R_PointToAngle2`), `pointtodist vx vy x y`, `aproxdist dx dy`,
  `slopediv num den`, `finesine i`, `finetangent i`, `tantoangle i`,
  `divlineside x y dlx dly dldx dldy`, `prandom n`, `mrandom n`,
  `clearrandom`. One output line each. The random state starts cleared.
* `wad`: loads the IWAD alone (`W_AddFile`, `W_GenerateHashTable`), writes
  `numlumps N`, then for `name NAME`: `NAME <num> <len> <hash>` or
  `NAME -1`; for `num I`: `I <name> <len> <hash>` or `I -`.
* `patch`: draws patches with `V_DrawPatch`/`V_DrawPatchFlipped` into a
  320×200 buffer: `clear c`, `patch NAME x y`, `patchflip NAME x y`,
  `hash 0` (writes the buffer's hash).
* `texture`: after `R_InitData` and `R_InitSprites`: `counts`,
  `colormaps`, `texture NAME` (number, width, height, patch count, width
  mask, composite size, and a hash over every column's lump and offset and
  the composite's bytes), `flat NAME`, `spritelump I`, `sprite I`.

## Rules the reference follows that a port must follow too

doomgeneric reads memory it never wrote in a few places. The harness build
makes those reads deterministic, and the port must give the same results:

* zone memory (`Z_Malloc`) and `malloc` memory start as zero bytes;
* uninitialised local variables are zero (`-ftrivial-auto-var-init=zero`);
* every zone block is followed by 256 zero bytes, so reading past the end
  of a lump, a cached patch or a composite texture (e.g. drawing a column
  taller than its patch) reads zeros;
* signed integer overflow wraps (`-fwrapv`). In Rust use `wrapping_*`
  where the C wraps: release builds keep overflow checks on;
* the `finetangent` index is masked to its table size (`angle &
  (FINEANGLES / 2 - 1)`), so a wall seen edge-on reads the wrapped entry
  instead of rodata that happens to follow the table. Mask it the same way.

If you find a trace that depends on anything else that is not in the
script (addresses, uninitialised memory this list misses), that is a bug in
the reference: report it (hand the task back with reason
`spec_seems_wrong` and the script) rather than imitating it.
