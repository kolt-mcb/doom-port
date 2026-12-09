#!/bin/sh
# TAP. Plays the real doomrs program the way a person would, inside the play
# image: a virtual screen, a virtual sound card that records what it plays,
# and key presses sent through the X server. What it sees and hears is
# compared with the C original (ref/build/doomref) given the same keys.
#
#   session 1: doomrs -iwad freedoom1.wad
#     the window opens and shows the title screen, Escape opens the main
#     menu, Return x3 starts a new game, and music plays out loud;
#   session 2: doomrs -iwad freedoom1.wad -warp 1 1 -nomusic
#     E1M1 appears as in the original, the Up arrow walks forward, and
#     Ctrl fires the pistol with its sound out loud.
#
# Screenshots (.png, with the reference frame they were matched against),
# the recorded audio (.wav) and logs stay in .play/check/ to look at.
# Before port/crates/doomrs-frontend exists every test is skipped.
set -u
root=$(cd "$(dirname "$0")/../.." && pwd)
lib="$root/scripts/play/playlib.py"
out="$root/.play/check"; rm -rf "$out"; mkdir -p "$out"
n=0; res=""
add() { n=$((n+1)); res="$res
$1 $n - $2"; }
ok() { add ok "$1"; }
no() { add "not ok" "$1"; shift; for l in "$@"; do res="$res
# $l"; done; }
# ge A B: is the decimal A >= B?
ge() { python3 -c "import sys; sys.exit(0 if float(sys.argv[1]) >= float(sys.argv[2]) else 1)" "$1" "$2"; }
finish() { echo "1..$n$res"; echo "# screenshots, audio and logs: .play/check/"; exit 0; }

NAMES="builds window title menu newgame music level walk fire"
if [ ! -d "$root/port/crates/doomrs-frontend" ]; then
  for t in $NAMES; do ok "$t # SKIP no port/crates/doomrs-frontend crate yet"; done
  finish
fi

# The reference: the same keys at fixed ticks, every frame kept.
if ! sh "$root/ref/build.sh"; then echo "Bail out! reference does not build"; exit 1; fi
mkdir -p "$out/ref"
ref() { # ref NAME TICS LINES...: run doomref on a game script.
  name=$1 tics=$2; shift 2
  { echo "doomrs-script 1"; echo "mode game"; echo "iwad freedoom1.wad"; for l in "$@"; do echo "$l"; done; echo "tics $tics"; } >"$out/ref/$name.script"
  mkdir -p "$out/ref/$name.run"
  (cd "$out/ref/$name.run" && "$root/ref/build/doomref" --full "$out/ref/$name.full" "$root/ref/wads" "$out/ref/$name.script" "$out/ref/$name.trace") >/dev/null 2>&1
}
ref title 300
ref menu 140 "key 70 down 27" "key 72 up 27"
ref newgame 400 "key 70 down 27" "key 72 up 27" "key 90 down 13" "key 92 up 13" "key 110 down 13" "key 112 up 13" "key 130 down 13" "key 132 up 13"
ref level 300 "arg -warp" "arg 1" "arg 1" "arg -nomusic"
ref fire 300 "arg -warp" "arg 1" "arg 1" "arg -nomusic" "key 100 down 163" "key 104 up 163"
grep -q "^S start pistol" "$out/ref/fire.trace" || { echo "Bail out! the reference did not play the pistol sound"; exit 1; }

if bin=$(sh -c 'root=$1; . "$root/scripts/play/lib.sh"; play_build' sh "$root" 2>"$out/build.log"); then ok "builds: doomrs builds offline"
else no "builds: doomrs builds offline" "$(tail -15 "$out/build.log")"
  for t in window title menu newgame music level walk fire; do no "$t # doomrs did not build"; done; finish; fi

# ---- session 1 ----
play="$out/s1"; mkdir -p "$play"; . "$root/scripts/play/lib.sh"
if ! play_start 2>"$play/start.log"; then echo "Bail out! virtual screen or sound card did not start: $(cat "$play/start.log")"; exit 1; fi
if play_launch "$bin" 2>"$play/launch.log"; then ok "window: doomrs opens a window"; s1=1
else no "window: doomrs opens a window" "$(cat "$play/launch.log")"; s1=0; fi
if [ $s1 = 1 ]; then
  sleep 1.5; play_shot title
  m=$(python3 "$lib" match "$play/title.ppm" "$out/ref/title.full" "$out/ref/title.trace" 0 300 "$play/title.ref.ppm" 2>&1)
  if ge "${m%% *}" 0.995 2>/dev/null; then ok "title: the window shows the title screen as the original draws it ($m)"
  else no "title: the window shows the title screen as the original draws it" "best match: $m (needs 0.995)"; fi
  play_key Escape; sleep 1; play_shot menu
  m=$(python3 "$lib" match "$play/menu.ppm" "$out/ref/menu.full" "$out/ref/menu.trace" 72 140 "$play/menu.ref.ppm" 2>&1)
  if ge "${m%% *}" 0.995 2>/dev/null; then ok "menu: Escape opens the main menu as in the original ($m)"
  else no "menu: Escape opens the main menu as in the original" "best match: $m (needs 0.995)"; fi
  play_key Return; sleep 0.5; play_key Return; sleep 0.5; play_key Return; sleep 3; play_shot newgame
  m=$(python3 "$lib" match "$play/newgame.ppm" "$out/ref/newgame.full" "$out/ref/newgame.trace" 160 400 "$play/newgame.ref.ppm" 2>&1)
  if ge "${m%% *}" 0.85 2>/dev/null; then ok "newgame: Return x3 starts a new game in E1M1 as in the original ($m)"
  else no "newgame: Return x3 starts a new game in E1M1 as in the original" "best match: $m (needs 0.85: the face and animations may differ)"; fi
else for t in title menu newgame; do no "$t # no window"; done; fi
play_stop
if [ $s1 = 1 ]; then
  a=$(python3 "$lib" at "$play" window); b=$(python3 "$lib" at "$play" key Escape)
  v=$(python3 "$lib" loud "$play" "$(python3 -c "print($a+0.5)")" "$b")
  if ge "$v" 0.003; then ok "music: the title music plays out loud (RMS $v)"
  else no "music: the title music plays out loud" "RMS $v between the window opening and Escape (needs 0.003)"; fi
else no "music # no window"; fi

# ---- session 2 ----
play="$out/s2"; mkdir -p "$play"; play_pid=""; . "$root/scripts/play/lib.sh"
if ! play_start 2>"$play/start.log"; then echo "Bail out! virtual screen or sound card did not start: $(cat "$play/start.log")"; exit 1; fi
if play_launch "$bin" -warp 1 1 -nomusic 2>"$play/launch.log"; then s2=1; else s2=0; fi
if [ $s2 = 1 ]; then
  sleep 2; play_shot level
  m=$(python3 "$lib" match "$play/level.ppm" "$out/ref/level.full" "$out/ref/level.trace" 20 300 "$play/level.ref.ppm" 2>&1)
  if ge "${m%% *}" 0.85 2>/dev/null; then ok "level: -warp 1 1 shows E1M1 as the original draws it ($m)"
  else no "level: -warp 1 1 shows E1M1 as the original draws it" "best match: $m (needs 0.85)"; fi
  play_key Up 1.0; sleep 0.3; play_shot walk
  d=$(python3 "$lib" diff "$play/level.ppm" "$play/walk.ppm" 2>&1)
  if ge "$d" 0.10 2>/dev/null; then ok "walk: holding Up walks forward ($d of the screen changed)"
  else no "walk: holding Up walks forward" "only $d of the screen changed (needs 0.10)"; fi
  sleep 1; play_key Control_L 0.1; sleep 1.2; play_shot fire
else no "level: -warp 1 1 shows E1M1 # $(cat "$play/launch.log")"; no "walk # no window"; fi
play_stop
if [ $s2 = 1 ]; then
  f=$(python3 "$lib" at "$play" key Control_L)
  before=$(python3 "$lib" loud "$play" "$(python3 -c "print($f-0.8)")" "$(python3 -c "print($f-0.15)")")
  after=$(python3 "$lib" loud "$play" "$(python3 -c "print($f-0.15)")" "$(python3 -c "print($f+0.9)")")
  if ge "$after" 0.01 && ge "$after" "$(python3 -c "print(4*$before)")"; then ok "fire: Ctrl fires and the pistol sound plays out loud (RMS $before before, $after after)"
  else no "fire: Ctrl fires and the pistol sound plays out loud" "RMS $before before Ctrl, $after after (needs >= 0.01 and 4x before)"; fi
else no "fire # no window"; fi
finish
