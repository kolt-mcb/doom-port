# Changes to doomgeneric in ref/doomgeneric

Upstream: https://github.com/ozkl/doomgeneric at commit
e257a09527062bfb986b6e5e0780839b6cbd5b71 (GPL-2.0). Every change is guarded by
`#ifdef DG_HARNESS`, which only the harness build (ref/Makefile) defines.

| file | change | why |
|---|---|---|
| i_sound.c | do not include `<SDL_mixer.h>` | the harness provides the sound and music modules (logging, no SDL) |
| i_video.c | `I_SetPalette` reports the gamma-corrected palette to the harness | frames are hashed as RGB |
| g_game.c | `G_BuildTiccmd` calls `DG_HarnessTiccmd`; `G_Ticker` calls `DG_HarnessAfterTicker` at its end | `sim` mode supplies ticcmds and dumps state after each tic |
| z_zone.c | `Z_Malloc` adds 256 bytes to each block and zero-fills the block | reads past a lump's end and of never-written zone memory are deterministic |
| i_system.c | zone size 64 MiB (instead of 6) | room for the padding |
| r_segs.c | `R_RenderSegLoop` masks the finetangent index (`angle &= FINEANGLES / 2 - 1`) | `finetangent` holds 4096 entries but `angle` runs to 8191, so an edge-on wall read whatever rodata happened to follow the table and the `V` hash depended on the link layout. Masking is the rule the `finetangent` op of `dg_harness.c` already applies (issue #16) |

Build flags (ref/Makefile): `-fwrapv -fno-strict-aliasing
-ftrivial-auto-var-init=zero`, and `malloc` wrapped to `calloc`. The
original's behaviour is otherwise unchanged; spec/HARNESS.md lists the rules
these choices imply for the port.

The IWADs in ref/wads are Freedoom 0.13.0 (https://freedoom.github.io),
under the licence in ref/wads/COPYING-freedoom.txt.
