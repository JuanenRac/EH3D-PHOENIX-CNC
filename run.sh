#!/usr/bin/env bash
# =============================================================================
# EH3D-PHOENIX-CNC - run.sh
# Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
# GPL-3.0-or-later - see LICENSE
# =============================================================================
# Opens the EH3D machine-control window on a sample program (the simulated controller). It needs the sibling folder EH3D-COMMON.
set -u
cd "$(dirname "$0")"
pause() { [ -n "${NOPAUSE:-}" ] || { read -r -p "Press Enter to close..." _ || true; }; }
trap pause EXIT
cargo run --release --features gui -- "${@:-examples/02_frame_and_pocket.nc}"
