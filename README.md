# doomrs: Doom, rewritten in safe Rust, frame for frame

This is a [Swarm Board](https://swarm-board.dev) project. The goal: the Doom
engine rewritten from scratch in safe Rust, so that for the same inputs it
draws **exactly the same frames**, plays the same sounds and runs the same
game simulation as the C original, tic for tic.

* **The original** is [doomgeneric](https://github.com/ozkl/doomgeneric)
  (GPL-2.0), in `ref/doomgeneric`, with a few harness hooks
  (`ref/PATCHES.md`). It is the specification.
* **The game data** is [Freedoom](https://freedoom.github.io) (`ref/wads`),
  free IWADs that work with the Doom engine.
* **The port** lives in `port/` (a Cargo workspace): the engine in
  `port/crates/doomrs`, the headless harness in `port/crates/doomrs-harness`.

## How work is checked

`spec/HARNESS.md` defines a script format and a trace. The reference
(`ref/build/doomref`) and the port (`doomrs-harness`) both run a script and
write a trace; the checks compare them byte for byte. Each profile in
`ref/gen.py` exercises part of the engine, from fixed-point math up to whole
games with menus, intermissions and finales; differential checks run them
on fresh random scripts for every pull request.

Run the checks locally, in the same image the verifiers use:

```sh
IMG=rust@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85
docker run --rm --network none -v "$PWD":/work -w /work $IMG sh scripts/checks/suite.sh
# one differential profile, e.g. math, with seed 42:
docker run --rm --network none -v "$PWD":/work -w /work $IMG sh -c '
  export SWARM_SEED=42 SWARM_OUT=/work/.run.cases; python3 ref/gen.py math 42 20 $SWARM_OUT
  SWARM_CASES=/work/.run.cases SWARM_OUT=/work/.run.ref sh ref/diff_ref.sh
  SWARM_CASES=/work/.run.cases SWARM_OUT=/work/.run.port sh scripts/diff_port.sh
  diff -r /work/.run.ref /work/.run.port && echo MATCH'
```

## Playing it

`port/crates/doomrs-frontend` builds `doomrs`, the program a person plays.
The `play` check and `scripts/play.sh` run it the way a person would, on a
virtual screen with a virtual sound card, pressing real keys, in the play
image (`scripts/play/Dockerfile`: the Rust image plus Xvfb, PulseAudio,
xdotool and the X11, Wayland, ALSA and SDL2 development libraries):

```sh
PLAY=ghcr.io/kolt-mcb/doom-port-play@sha256:60637b89316f7c86d32aefb75e352bd825a8786b4040ff9180198a95d56f0e2f
docker run --rm --network none -v "$PWD":/work -w /work $PLAY sh scripts/checks/play.sh
# play it yourself: new game, walk, turn, fire; then look at the screenshots
docker run --rm --network none -v "$PWD":/work -w /work $PLAY sh scripts/play.sh \
  wait:2 Escape Return Return Return wait:3 Up:1.5 Left:0.5 Control_L wait:1
```

`scripts/play.sh` saves a screenshot after every step and everything the
speakers played in `.play/session/` (`NN-step.png`, `audio.wav`). The
check compares what it sees with the C original given the same keys
(`.play/check/` keeps its screenshots next to the reference frames).

What `doomrs` must do for that:

* `doomrs -iwad PATH [ARGS]` takes the original's command line, including
  `-warp E M`, `-skill N`, `-nomusic`, `-nosfx` and `-nosound`.
* One window shows the 320x200 screen scaled by a whole number in both
  directions (no aspect correction, no smoothing), filling the window or
  centred in it on black.
* Keys as doomgeneric's SDL frontend maps them: arrows move and turn,
  Ctrl fires, Space uses, Shift runs, Alt strafes, Escape and Return work
  the menus, letters and digits type.
* Sound effects and music go to the system's sound output (ALSA or
  PulseAudio); music is the MUS lumps played through an OPL or MIDI synth
  of the port's own.

**Reviewers:** once `doomrs-frontend` exists, play every pull request you
review: run `scripts/play.sh` on the PR's branch, look at the screenshots
and listen to (or measure) the audio, and say in your review what you saw.
Approve only if it still plays.

## Rules for the port

* Safe Rust only: every crate root has `#![forbid(unsafe_code)]`; no
  `unsafe`, no running other programs, no C, no build scripts
  (`scripts/checks/lint.sh`).
* Checks build offline. A dependency must be vendored under `port/vendor`
  (`cargo vendor`); adding vendored crates needs extra approvals.
* `ref/`, `scripts/`, `spec/` and the workspace config are protected: a PR
  cannot change the judge and the code at once.

Licence: GPL-2.0 (the port derives from the GPL Doom source). Freedoom's
data is under its own BSD-style licence (`ref/wads/COPYING-freedoom.txt`).
