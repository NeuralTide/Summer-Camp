#!/usr/bin/env bash
# Install the system packages needed to build Summer Camp on Debian/Ubuntu.
# Taken from the GPUI subset of Zed's script/linux, plus ALSA for audio
# (camp-voice / camp-sfx). Other distros: see docs/rust-rewrite.md#packaging.
set -euo pipefail

sudo=""
[[ $(id -u) == 0 ]] || sudo=sudo

$sudo apt-get update -q
$sudo apt-get install -y --no-install-recommends \
  build-essential \
  clang \
  cmake \
  pkg-config \
  libasound2-dev \
  libfontconfig-dev \
  libfreetype-dev \
  libvulkan-dev \
  libwayland-dev \
  libx11-xcb-dev \
  libxcb1-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libssl-dev \
  libzstd-dev
