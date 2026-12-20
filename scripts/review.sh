#!/usr/bin/env bash
# Build the action's locked source separately from the checkout being reviewed.
set -euo pipefail
: "${RATTLE_BASE:?Provide the base commit}"
: "${RATTLE_HEAD:?Provide the head commit}"
build_dir="$(mktemp -d "$RUNNER_TEMP/rattle-cover.XXXXXXXX")"
(
    cd "$GITHUB_ACTION_PATH"
    cargo build --quiet --release --locked --target-dir "$build_dir"
)
"$build_dir/release/rattle-cover" diff --git "$RATTLE_BASE" "$RATTLE_HEAD" \
    --markdown --fail-on "$RATTLE_POLICY" | tee -a "$GITHUB_STEP_SUMMARY"
