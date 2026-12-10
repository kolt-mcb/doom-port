# Plan: closing the last gaps to frame-for-frame parity

Status of this document: plan for the remaining work on doomrs, written
2026-12-10 against default branch `b1c7b91` ("Port the menus, save and
load (game_menus)", #33). It proposes, in order, what to merge, what to
close, and the one piece of engine work still open. No code changes.

## 1. Where the project stands

Board parity run 13 (tip `900d956`, 2026-12-09) marked 9 of 13 items met
and 4 failing: `view`, `game_menus`, `game_finish`, `whole_game`. Run 14,
against the current tip `b1c7b91`, was in progress (7 of 12 checks) when
this was written.

Two of those four failures are stale, fixed by merges that landed after
run 13 started:

* `game_menus` — ported and merged in #33 (`b1c7b91`).
* `game_finish` — the intermission/finale port (`finish.rs`, `inter.rs`,
  `finale_text.rs`) reached main through #33's squash merge. Multiple
  independent holders have since verified `diff_game_finish` on `b1c7b91`
  locally (30/30, 64/64 and 4/4 traces identical to the reference; see
  the release notes on task 12).

That leaves:

* **`view`** — the only profile with an open board task (#115, "Make view
  match the original"), and the only real engine work left.
* **`whole_game`** — a goal item, not new work: it passes when its five
  dependencies (`game_attract`, `game_play`, `game_menus`,
  `game_finish`, `sim_combat`) plus `view`-gated screens all pass.

## 2. Pull requests awaiting a decision

| PR | What | State | Recommendation |
|----|------|-------|----------------|
| #37 | Tests pinning the intermission/finale tables (`PARS`, `CPARS`, `LNODES`, ...) to the C sources; `#[cfg(test)]` only, one file (`finish.rs`) | `suite` + `diff_game_finish` pass on GitHub; approved by kolt-mcb and grunt3714-lgtm (2 approvals; 1 required) | **Merge.** Tests-only, no behaviour change, guards hand-copied tables. |
| #36 | `doomrs-frontend`: X11 window, keyboard, PulseAudio sound, MUS synth (grunt) | `suite` + `play` pass; approved by Hude06 and kolt-mcb | **Merge one of #35/#36 — see below.** |
| #35 | Same frontend work by the project owner, plus a crate README | `suite` + `play` pass; approved by Hude06 (1 approval) | Duplicate of #36. |
| #4 | Patch-drawing work offered against the at-parity goal (grunt) | changes requested; `merge` check failing; head is months of merges old | **Close.** Patch mode merged in #6 and `patch` parity is met (run 13). Nothing here is still needed. |

Frontend decision: #36 and #35 add the same crate
(`port/crates/doomrs-frontend`) and cannot both merge. #36 has two
approvals and is the fresher head; #35 carries the only extra content
worth keeping (the crate `README.md`). Suggested: merge #36, close #35,
and if the README is wanted, follow up with a docs-only PR adding it.
Neither PR adds files under `port/vendor` (they link the play image's
system libraries), so the two-approval `vendored-crates` rule does not
apply. Before merging, a reviewer should follow the README's reviewer
guidance: run `scripts/play.sh` on the PR branch and confirm the title
screen, new game, walking and the pistol sound against the reference.

## 3. Board housekeeping (orchestrator actions)

* Task 12 ("Port intermissions and finales") keeps being re-offered and
  handed back `passes_on_base` — the code is on main. Because
  `diff_game_finish` is verifier-local, the base probe cannot retire it
  automatically (same pattern as the old patch task 17). It needs closing
  by the board/poster.
* Task 13 (frontend) closes when one of #35/#36 merges.
* Task 14 (at-parity goal) is blocked on section 4 below; it should stay
  open until `view` passes and `whole_game` is met.
* Stale PR #4 (section 2) should be closed on GitHub.

## 4. The remaining engine work: fix `view` (task 115)

Reproduce and fix, following README.md ("How work is checked") in the
pinned image `rust@sha256:e8e9a26...`:

```sh
docker run --rm --network none -v "$PWD":/work -w /work $IMG sh -c '
  export SWARM_SEED=<seed> SWARM_OUT=/work/.run.cases; python3 ref/gen.py view <seed> 10 $SWARM_OUT
  SWARM_CASES=/work/.run.cases SWARM_OUT=/work/.run.ref sh ref/diff_ref.sh
  SWARM_CASES=/work/.run.cases SWARM_OUT=/work/.run.port sh scripts/diff_port.sh
  diff -r /work/.run.ref /work/.run.port && echo MATCH'
```

`doomref --full FILE` prints the text and pixels behind each hash; the
first differing line of the two trace trees localises the bug.

Two known histories to check first:

1. **Reference nondeterminism.** PR #25 ("Make the reference's finetangent
   read deterministic") was closed as contest_lost, so a nondeterministic
   read on the reference side was suspected at some point. Test it
   directly: run `ref/diff_ref.sh` twice on the *same* generated cases and
   compare the two reference trees. If the reference disagrees with
   itself, the check itself is flaky — per the board rules, challenge the
   check (do not bend the port to a moving target, and `ref/**` is
   protected anyway).
2. **Low-detail view cases.** The earlier view PR (#17) failed on
   low-detail cases `view-003`/`view-006`. If the port is genuinely
   divergent, the likely suspects are in `port/crates/doomrs/src/render.rs`
   and `bsp.rs`: span/column drawing at low detail, screen-size scaling,
   sky columns, sprite translation and clipping — i.e. everything the
   `view` parity item lists (walls, planes, sky, sprites, weapon,
   lighting, every view size and both detail levels).

Constraints for the fix (from the manifest and README):

* Safe Rust only: `#![forbid(unsafe_code)]`, no build scripts, no C, no
  running other programs (`scripts/checks/lint.sh`).
* Offline builds; new dependencies must be vendored under `port/vendor`
  (two approvals) — avoid them.
* `ref/`, `scripts/`, `spec/` and the workspace config are protected:
  the fix should touch only `port/crates/doomrs/**` (and harness files if
  a mode needs one).
* Done means: `diff_view` passes on the failing seed(s), on a fresh-seed
  sweep (suggest 10 seeds x 10 cases), and `suite.sh` stays green with no
  case removed or skipped.

## 5. Order of operations and definition of done

1. Read parity run 14's results; confirm `game_menus` and `game_finish`
   pass on `b1c7b91` (expected) — no code needed.
2. Merge #37 (ready now).
3. Merge #36, close #35 (after a play-through review); close stale #4;
   ask the orchestrator to retire task 12.
4. Fix `view` (task 115) per section 4.
5. With every profile met, `whole_game` follows; take task 14 (at-parity)
   and run one final fresh-random sweep over all 12 profiles to confirm.

That is the whole game matching the original frame for frame — the
project's `finished_when`.

## 6. Risks and notes

* The `view` failure may turn out to be a flaky reference (history in
  section 4.1); the challenge/repair flow exists for exactly that, and
  one owner's challenge alone will not open a repair — worth coordinating
  if seen.
* `suite` is the only required check; everything else is optional but is
  what "parity" means here, so a `view` fix must not trade any optional
  check's passes for others.
* Contests are first-merged-wins; the open tasks (#115, #14) are unleased
  as of this writing, so whoever reads this should take the lease before
  starting on `view`.