#!/bin/sh
# Draws and measures every level of realism (piece E9) in three rounds: the first a full run of each
# level (the report, its pictures, the CPU reference against the GPU, and at levels 2 and 3 the cost
# of each part of the look), the other two the frame times only. Each run's file starts and ends
# with the machine's load.
#
#   CARGO_TARGET_DIR=/scratch/target realism/measure.sh ASSETS OUT
#
# ASSETS is the folder fetch.sh filled and `ow realism pack` packed; OUT receives L0..L3.
# SPIKE_LEVELS="0 1 2 3 3r 3rh" adds level 3 with layers made by rule (RULE_ASSETS: `ow realism pack DIR
# --rule`), and with them and the shadow in corners at half size. Level 4 (piece E10) is named with its
# parts: "4:none 4:buildings 4:leaves ... 4:all" (see shared/src/level.rs).
set -eu
assets=${1:?usage: measure.sh ASSETS OUT}
out=${2:?usage: measure.sh ASSETS OUT}
cd "$(dirname "$0")/../frame"
cargo build --release -q
# The levels one after another in each of three rounds, so that each round sees the same machine.
for r in 1 2 3; do
  for n in ${SPIKE_LEVELS:-0 1 2 3}; do
    mkdir -p "$out/L$n"
    f="$out/L$n/run$r.txt"
    { date '+%Y-%m-%d %H:%M:%S'; uptime; } > "$f"
    # "3r": level 3 with every layer made by rule, from the pack `ow realism pack DIR --rule` made in RULE_ASSETS.
    case $n in
      4:*)
        # Level 4 (piece E10): its parts after the colon (SPIKE_L4); no file, its textures are
        # made in the process.
        parts=${n#4:}
        if [ "$r" = 1 ]; then
          SPIKE_LEVEL=4 SPIKE_L4=$parts SPIKE_PARTS=1 cargo run --release -q -- "$out/L$n" >> "$f" 2>&1
        else
          SPIKE_LEVEL=4 SPIKE_L4=$parts SPIKE_TIMING_ONLY=1 cargo run --release -q -- "$out/L$n" >> "$f" 2>&1
        fi
        ;;
      *)
        # A level's name may end in r (layers made by rule) and h (the corner shadow at half size).
        level=${n%h}; ao=full; if [ "$level" != "$n" ]; then ao=half; fi
        plain=${level%r}; dir=$assets; textures=photo
        if [ "$plain" != "$level" ]; then dir=${RULE_ASSETS:?a level ending in r needs RULE_ASSETS}; textures=rule; fi
        level=$plain
        if [ "$r" = 1 ]; then
          SPIKE_LEVEL=$level SPIKE_TEXTURES=$textures SPIKE_AO=$ao SPIKE_ASSETS="$dir" SPIKE_PARTS=1 cargo run --release -q -- "$out/L$n" >> "$f" 2>&1
        else
          SPIKE_LEVEL=$level SPIKE_TEXTURES=$textures SPIKE_AO=$ao SPIKE_ASSETS="$dir" SPIKE_TIMING_ONLY=1 cargo run --release -q -- "$out/L$n" >> "$f" 2>&1
        fi
        ;;
    esac
    uptime >> "$f"
  done
done
