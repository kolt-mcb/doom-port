# Shared by scripts/play.sh and scripts/checks/play.sh: run the real doomrs
# program the way a person would, on a virtual screen (Xvfb) with a virtual
# sound card (a PulseAudio null sink that records everything played), and a
# fake keyboard (xdotool, through the XTEST extension, so the program sees
# ordinary key presses). Needs the play image (README.md, "Playing it").
#
# Source it with $root set to the repository and $play set to an empty
# directory for this session's screenshots, audio and logs.

play_t0=""

play_build() {
  # Builds doomrs (crate doomrs-frontend) offline and prints its path.
  export CARGO_HOME="$root/.cargo-home" CARGO_TARGET_DIR="$root/port/target" CARGO_NET_OFFLINE=true
  [ -d "$root/port/crates/doomrs-frontend" ] || { echo "no port/crates/doomrs-frontend crate yet" >&2; return 2; }
  (cd "$root/port" && cargo build --release --offline --locked -q -p doomrs-frontend --bin doomrs) >&2 || return 1
  echo "$root/port/target/release/doomrs"
}

play_start() {
  # Virtual screen and sound card for this session.
  mkdir -p "$play/home" "$play/xdg"
  chmod 700 "$play/xdg"
  export HOME="$play/home" XDG_RUNTIME_DIR="$play/xdg"
  play_disp=$(( ($$ % 400) + 100 ))
  Xvfb ":$play_disp" -screen 0 1600x1200x24 -nolisten tcp >"$play/xvfb.log" 2>&1 &
  play_xvfb=$!
  export DISPLAY=":$play_disp"
  i=0; until xdpyinfo >/dev/null 2>&1; do i=$((i+1)); [ $i -gt 100 ] && { echo "Xvfb did not start" >&2; cat "$play/xvfb.log" >&2; return 1; }; sleep 0.1; done
  pulseaudio --daemonize=no --exit-idle-time=-1 --disallow-exit -n \
    --load="module-native-protocol-unix" \
    --load="module-null-sink sink_name=speakers rate=22050 channels=2" \
    --load="module-always-sink" >"$play/pulse.log" 2>&1 &
  play_pulse=$!
  i=0; until pactl info >/dev/null 2>&1; do i=$((i+1)); [ $i -gt 100 ] && { echo "PulseAudio did not start" >&2; cat "$play/pulse.log" >&2; return 1; }; sleep 0.1; done
  pactl set-default-sink speakers
  # Everything the speakers play, from now on: mono s16le at 22050 Hz.
  parec -d speakers.monitor --latency-msec=20 --process-time-msec=20 --format=s16le --rate=22050 --channels=1 --raw >"$play/audio.raw" 2>"$play/parec.log" &
  play_rec=$!
  # The recording starts when parec has connected: wait for its first
  # samples, then date its start from how much it has written.
  i=0; until [ -s "$play/audio.raw" ]; do i=$((i+1)); [ $i -gt 200 ] && { echo "recording did not start" >&2; cat "$play/parec.log" >&2; return 1; }; sleep 0.05; done
  sleep 0.5
  play_t0=$(python3 -c 'import os,sys,time; print(f"{time.time() - os.path.getsize(sys.argv[1]) / 44100:.6f}")' "$play/audio.raw")
  : >"$play/events"
}

play_event() { echo "$(date +%s.%N) $*" >>"$play/events"; }

play_launch() {
  # play_launch BIN ARGS...: starts doomrs in $play/run and waits up to 60 s
  # for its window. Sets play_pid and play_win.
  mkdir -p "$play/run"
  bin=$1; shift
  (cd "$play/run" && exec "$bin" -iwad "$root/ref/wads/freedoom1.wad" "$@") >"$play/doomrs.log" 2>&1 &
  play_pid=$!
  play_event launch
  play_win=""
  i=0
  while [ -z "$play_win" ]; do
    kill -0 "$play_pid" 2>/dev/null || { echo "doomrs exited before opening a window" >&2; tail -20 "$play/doomrs.log" >&2; return 1; }
    i=$((i+1)); [ $i -gt 600 ] && { echo "no window after 60 s" >&2; return 1; }
    sleep 0.1
    play_win=$(python3 "$root/scripts/play/playlib.py" window) || play_win=""
  done
  play_event window "$play_win"
  xdotool windowfocus --sync "$play_win" 2>/dev/null || xdotool windowfocus "$play_win"
}

play_shot() {
  # play_shot NAME: screenshot of doomrs's window as $play/NAME.ppm and .png.
  import -depth 8 -window "$play_win" "ppm:$play/$1.ppm" 2>>"$play/import.log" || return 1
  convert "$play/$1.ppm" "$play/$1.png" 2>/dev/null
  play_event shot "$1"
}

play_key() {
  # play_key KEY [HOLD_S]: press and release a key (xdotool key names:
  # Escape Return Up Down Left Right Control_L space y n ...).
  xdotool keydown "$1"; sleep "${2:-0.15}"; xdotool keyup "$1"
  play_event key "$1" "${2:-0.15}"
}

play_stop() {
  sleep 0.5
  [ -n "${play_pid:-}" ] && kill "$play_pid" 2>/dev/null
  [ -n "${play_rec:-}" ] && kill -INT "$play_rec" 2>/dev/null
  sleep 0.3
  [ -n "${play_pulse:-}" ] && kill "$play_pulse" 2>/dev/null
  [ -n "${play_xvfb:-}" ] && kill "$play_xvfb" 2>/dev/null
  wait 2>/dev/null
  if [ -s "$play/audio.raw" ]; then
    python3 "$root/scripts/play/playlib.py" wav "$play/audio.raw" "$play/audio.wav"
  fi
  echo "$play_t0" >"$play/audio.t0"
  return 0
}
