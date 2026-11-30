#!/bin/bash
# Study spike: how long an edit to game code takes to show. Builds the game clean, then changes
# one number in src/lib.rs and builds again, natively and for wasm32, in dev and release.
#   CARGO_TARGET_DIR=/some/scratch/target ./time.sh
set -e
cd "$(dirname "$0")"
now() { python3 -c 'import time; print(time.time())'; }
took() { python3 -c "import sys; print(f'{float(sys.argv[2]) - float(sys.argv[1]):.2f} s')" "$1" "$2"; }
edit() { n=$((RANDOM % 900 + 100)); sed -i.bak "s/pub const STEP: f32 = [0-9.]*;/pub const STEP: f32 = 0.$n;/" src/lib.rs; rm -f src/lib.rs.bak; }
for mode in "" "--release"; do
  for target in "" "--target wasm32-unknown-unknown --lib"; do
    label="${mode:-dev} ${target:+wasm32}"; label="${label% }"; [ -z "$target" ] && label="$label native"
    cargo clean $mode ${target%% --lib} >/dev/null 2>&1 || true
    a=$(now); cargo build $mode $target >/dev/null 2>&1; b=$(now)
    echo "clean build, $label: $(took $a $b)"
    for k in 1 2 3; do
      edit; a=$(now); cargo build $mode $target >/dev/null 2>&1; b=$(now)
      echo "  after an edit, $label: $(took $a $b)"
    done
  done
done
sed -i.bak "s/pub const STEP: f32 = [0-9.]*;/pub const STEP: f32 = 0.25;/" src/lib.rs; rm -f src/lib.rs.bak
