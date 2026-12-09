#!/bin/sh
# Play doomrs yourself, inside the play image (README.md, "Playing it"):
#
#   sh scripts/play.sh [-- DOOMRS ARGS...] [STEP...]
#
# Builds doomrs, starts it on a virtual screen with a virtual sound card, and
# does the STEPs in order. After every step it saves a screenshot. Steps:
#
#   KEY          press and release a key (xdotool names: Escape Return Up
#                Down Left Right Control_L space y n Tab ...)
#   KEY:SECONDS  hold a key that long (Up:1.5 walks forward)
#   wait:SECONDS do nothing that long
#
# Everything lands in .play/session/: NN-step.png screenshots (look at
# them), audio.wav (everything the speakers played), doomrs.log, events.
# Example: start a new game, walk, turn, fire:
#
#   sh scripts/play.sh wait:2 Escape Return Return Return wait:3 Up:1.5 Left:0.5 Control_L wait:1
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
play="$root/.play/session"; rm -rf "$play"; mkdir -p "$play"
. "$root/scripts/play/lib.sh"
args=""
if [ "${1:-}" = "--" ]; then
  shift
  while [ $# -gt 0 ] && [ "$1" != "--" ]; do args="$args $1"; shift; done
  [ "${1:-}" = "--" ] && shift
fi
bin=$(play_build) || { echo "doomrs did not build (see above)"; exit 1; }
play_start || exit 1
# shellcheck disable=SC2086
play_launch "$bin" $args || { play_stop; echo "doomrs did not open a window: see $play/doomrs.log"; exit 1; }
sleep 1; play_shot 00-start
i=0
for step in "$@"; do
  i=$((i+1)); tag=$(printf '%02d' "$i")
  case "$step" in
    wait:*) sleep "${step#wait:}" ;;
    *:*) play_key "${step%%:*}" "${step#*:}"; sleep 0.3 ;;
    *) play_key "$step"; sleep 0.5 ;;
  esac
  kill -0 "$play_pid" 2>/dev/null || { echo "doomrs exited after step $i ($step)"; break; }
  play_shot "$tag-$(echo "$step" | tr -c 'A-Za-z0-9.\n' '_')"
done
play_stop
echo "screenshots: $(cd "$play" && ls *.png | tr '\n' ' ')"
echo "audio: $play/audio.wav ($(python3 "$root/scripts/play/playlib.py" loud "$play" 0 999) RMS overall)"
echo "all in $play"
