# doom-port play image: the project's Rust image plus a virtual screen (Xvfb),
# a virtual sound card (PulseAudio null sink, with ALSA routed to it), a fake
# keyboard (xdotool), screenshots (ImageMagick) and the development libraries
# a Rust window/audio frontend may link (X11, Wayland, xkbcommon, ALSA, SDL2).
FROM docker.io/library/rust@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      xvfb xauth x11-utils xdotool imagemagick \
      pulseaudio pulseaudio-utils libasound2-plugins alsa-utils \
      pkg-config libasound2-dev libpulse-dev \
      libx11-dev libx11-xcb-dev libxcursor-dev libxrandr-dev libxi-dev libxext-dev \
      libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libegl-dev libgl-dev \
      libsdl2-dev libsdl2-mixer-dev \
    && rm -rf /var/lib/apt/lists/*
# ALSA programs play into PulseAudio, so whatever the frontend uses is heard.
RUN printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' > /etc/asound.conf
LABEL org.opencontainers.image.source="https://github.com/kolt-mcb/doom-port" \
      org.opencontainers.image.description="doom-port play check: Rust + Xvfb + PulseAudio + xdotool" \
      org.opencontainers.image.licenses="GPL-2.0-only"
