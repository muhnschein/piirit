#!/bin/sh
# shellcheck disable=SC2154 # prog: set by the caller.
# Sourced, not run: container engine for build-in-container.sh and
# verify-release.sh. Caller sets `prog` (message prefix).
#
# pick_engine sets:
#   engine    docker | podman
#   rootless  1 when container root is the calling user, else 0
#
# PIIRIT_ENGINE=docker|podman forces one. Else Docker if its daemon answers
# (a podman-docker shim counts as Podman), else Podman.

pick_engine() {
    engine=${PIIRIT_ENGINE:-}
    if [ -z "$engine" ]; then
        if command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
            engine=docker
            docker --version 2>/dev/null | grep -qi podman && engine=podman
        elif command -v podman >/dev/null 2>&1; then
            engine=podman
        else
            echo "$prog: needs Podman or Docker; with the Sailfish SDK, use scripts/build-rpm.sh" >&2
            exit 1
        fi
    fi
    case "$engine" in
        docker | podman) ;;
        *) echo "$prog: PIIRIT_ENGINE is '$engine', not docker or podman" >&2; exit 2 ;;
    esac
    command -v "$engine" >/dev/null 2>&1 || {
        echo "$prog: $engine asked for, not installed" >&2
        exit 1
    }

    rootless=0
    if [ "$engine" = podman ]; then
        [ "$(podman info --format '{{.Host.Security.Rootless}}' 2>/dev/null)" = true ] && rootless=1
    else
        docker info --format '{{.SecurityOptions}}' 2>/dev/null | grep -q rootless && rootless=1
    fi
    return 0
}

# `run` with engine's defaults. Podman: SELinux labels off (Fedora otherwise
# denies the bind-mounted tree); Docker has no such default.
ctr_run() {
    if [ "$engine" = podman ]; then
        podman run --rm --security-opt label=disable "$@"
    else
        docker run --rm "$@"
    fi
    return
}

# Pull, tried again after a pause: a registry drops a connection now and then.
pull_image() {
    wanted=$1
    for pause in 10 20 40; do
        "$engine" pull "$wanted" && return 0
        echo "$prog: could not pull $wanted; again in $pause s" >&2
        sleep "$pause"
    done
    "$engine" pull "$wanted"
    return
}

# 0 if user's one range can grow to 1000000 ids where it is: none of another user's inside.
ids_free() {
    awk -F: -v me="$(id -un)" '
        $1 == me { start[FILENAME] = $2; mines[FILENAME]++ }
        $1 != me && NF == 3 { n++; file[n] = FILENAME; from[n] = $2; to[n] = $2 + $3 }
        END {
            for (f = 1; f < ARGC; f++) if (mines[ARGV[f]] != 1) exit 1
            for (i = 1; i <= n; i++) {
                mine = start[file[i]]
                if (from[i] < mine + 1000000 && to[i] > mine) exit 1
            }
        }' "$@" 2>/dev/null
    return
}

# Pulls unless present. Rootless Podman failing on ids: say what fixes it.
ctr_pull() {
    ref=$1
    "$engine" image inspect "$ref" >/dev/null 2>&1 && return 0
    pull_image "$ref" && return 0
    if [ "$engine" = podman ] && [ "$rootless" = 1 ]; then
        echo "$prog: if Podman said 'insufficient UIDs or GIDs', this image needs more" \
             "subordinate ids than your user has (images before 2026-10 use 100000+):" >&2
        # Widen the range there is: Podman refuses a second one overlapping it.
        if ids_free /etc/subuid /etc/subgid; then
            printf "    sudo sed -i 's/^%s:\\\\([0-9]*\\\\):.*/%s:\\\\1:1000000/' /etc/subuid /etc/subgid\\n" \
                "$(id -un)" "$(id -un)" >&2
        else
            echo "    give your user 1000000 ids in /etc/subuid and /etc/subgid that no other user" \
                 "has (ask the administrator; your range can't grow in place), then" >&2
        fi
        echo "    podman system migrate" >&2
    fi
    return 1
}
