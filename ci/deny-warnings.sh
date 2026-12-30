#!/bin/bash
# RUSTC_WORKSPACE_WRAPPER: rustc for our own crates, warnings denied. Dependencies don't pass here.
# bash: sh drops cargo's CARGO_BIN_EXE_fake-core-server from the environment (dash in a name).
set -eu

rustc=$1
shift
exec "$rustc" "$@" -D warnings
