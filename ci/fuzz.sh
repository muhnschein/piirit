#!/bin/sh
# Message parsers on input nobody wrote (rust/fuzz, checks in
# rust/piirit-shim/src/parser_checks.rs). PR gate runs the same checks on fixed
# cases; here new ones each run: proptest with a fresh seed, then libFuzzer
# growing inputs by coverage, FUZZ_SECONDS a target.
#
# Red = input breaking a check: proptest prints it (rerun: seed in log),
# libFuzzer saves it in rust/fuzz/artifacts/<target>/. Add as unit test beside
# the parser, fix.
#
# Nightly only (libFuzzer's coverage flags), pinned like ci/leak-check.sh.
# scheduled.yml runs weekly. Local:
#   rustup toolchain install nightly-2026-10-12 --profile minimal
#   cargo install --locked cargo-fuzz
#   ./ci/fuzz.sh                  (or: make fuzz)
# Args = libFuzzer targets, default all: `FUZZ_SECONDS=30 ./ci/fuzz.sh html`.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
toolchain=${FUZZ_TOOLCHAIN:-nightly-2026-10-12}
seconds=${FUZZ_SECONDS:-300}
cases=${PROPTEST_CASES:-1000000}
seed=${PROPTEST_RNG_SEED:-$(date +%s)}
# cargo-fuzz builds for the target it was built for itself: CI's prebuilt one is
# musl, runner's nightly has no musl std ("can't find crate for `std`").
host=$(rustc "+$toolchain" -vV | sed -n 's/^host: //p')

[ $# -gt 0 ] || set -- markdown links html connectivity

cd "$root/rust"
failed=""

echo "== proptest: $cases cases a property, PROPTEST_RNG_SEED=$seed =="
if ! PROPTEST_CASES="$cases" PROPTEST_RNG_SEED="$seed" \
    cargo "+$toolchain" test --locked --release --manifest-path fuzz/Cargo.toml; then
    failed="$failed proptest"
fi

for target in "$@"; do
    echo "== fuzz: $target, ${seconds}s =="
    # Grown inputs: kept between local runs, not committed. Seeds: read only.
    mkdir -p "fuzz/corpus/$target"
    # No sanitizer: parsers have no `unsafe`, and it halves inputs per second.
    # Debug assertions: overflow panics here, wraps on phone. -timeout: input
    # stuck 30 s is a finding, not a hung job.
    if ! cargo "+$toolchain" fuzz run --target "$host" --sanitizer none \
        --debug-assertions "$target" "fuzz/corpus/$target" "fuzz/seeds/$target" -- \
        -max_total_time="$seconds" -timeout=30 -print_final_stats=1; then
        # One failing target should not hide another.
        failed="$failed $target"
    fi
done

if [ -n "$failed" ]; then
    echo "fuzz: FAIL$failed (libFuzzer's inputs: rust/fuzz/artifacts/)" >&2
    exit 1
fi
echo "fuzz: ok"
