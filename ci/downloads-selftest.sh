#!/bin/sh
# Prove downloads are tried again: one dropped connection turned required checks
# and device builds red. Static for curl (its own --retry), stand-ins for the rest.
set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
status=0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

ok() { echo "selftest: ok   $1"; }
bad() { echo "selftest: FAIL $1" >&2; status=1; }

# Every fetch: https-only curl line. --retry alone skips dropped and refused connections.
once=$(find "$root/scripts" "$root/ci" -name '*.sh' ! -name downloads-selftest.sh -exec cat {} + |
    sed -e ':a' -e '/\\$/{N;s/\\\n//;ta' -e '}' |
    grep -- "curl .*--proto '=https'" | grep -v -- '--retry [1-9].*--retry-all-errors' || true)
if [ -z "$once" ]; then ok "every curl download is tried again on any error"
else bad "curl downloads tried once: $once"; fi

# Stand-in engine and sleep: fails $1 times, then works.
pulls() {
    echo "$1" > "$work/left"
    : > "$work/calls"
    printf '%s\n' '#!/bin/sh' "echo \"\$*\" >> '$work/calls'" "left=\$(cat '$work/left')" \
        "echo \$((left - 1)) > '$work/left'" "[ \"\$left\" -le 0 ]" > "$work/engine"
    chmod +x "$work/engine"
    (
        # shellcheck disable=SC2034 # read by the sourced file.
        prog=selftest engine=$work/engine
        # shellcheck source=scripts/container-engine.sh
        . "$root/scripts/container-engine.sh"
        sleep() { :; }
        pull_image some/image 2>/dev/null
    )
}
if pulls 1 && [ "$(grep -cx 'pull some/image' "$work/calls")" = 2 ]; then
    ok "an image pull that fails once is tried again"
else bad "an image pull that fails once is not tried again"; fi
if ! pulls 99 && [ "$(grep -c . "$work/calls")" = 4 ]; then
    ok "an image that can't be pulled fails after four tries"
else bad "an image that can't be pulled: want failure after four tries"; fi
# May user's subordinate ids grow in place, with $1 as the other user's line?
grows() {
    printf '%s:100000:65536\n%s\n' "$(id -un)" "$1" > "$work/subuid"
    (
        # shellcheck disable=SC2030 # read by the sourced file, here only.
        prog=selftest
        # shellcheck source=scripts/container-engine.sh
        . "$root/scripts/container-engine.sh"
        ids_free "$work/subuid"
    )
}
if grows someone:2000000:65536 && ! grows someone:165536:65536 && ! grows someone:0:100001 \
    && ! grows "$(id -un):231072:65536"; then
    ok "the podman hint widens no range into another user's"
else bad "the podman hint: want in-place growth only where no other user's ids are"; fi
# shellcheck disable=SC2016 # the scripts' text, not ours.
bare=$(grep -nE '(docker|podman|"\$engine") pull ' "$root"/ci/*.sh "$root"/scripts/*.sh \
    "$root"/.github/workflows/*.yml |
    grep -v -e '/scripts/container-engine.sh:' -e '/ci/downloads-selftest.sh:' || true)
if [ -z "$bare" ]; then ok "every image pull goes through pull_image"
else bad "image pulls tried once: $bare"; fi

if command -v python3 >/dev/null 2>&1; then
    if PYTHONDONTWRITEBYTECODE=1 python3 - "$root/scripts/fetch-emoji.py" "$work" 2>"$work/python" <<'PY'
import importlib.util
import os
import subprocess
import sys
import tempfile

spec = importlib.util.spec_from_file_location("fetch_emoji", sys.argv[1])
emoji = importlib.util.module_from_spec(spec)
spec.loader.exec_module(emoji)
emoji.time.sleep = lambda _: None


def dropping(times):
    calls = []

    def download():
        calls.append(1)
        if len(calls) <= times:
            raise emoji.urllib.error.URLError("dropped")
        return b"data"

    return download, calls


download, calls = dropping(1)
assert emoji.retried(download) == b"data" and len(calls) == 2
download, calls = dropping(99)
try:
    emoji.retried(download)
except OSError:
    assert len(calls) == 5
else:
    raise AssertionError("no failure")

# First clone drops midway, leaving its directory: git refuses a full one.
clones = []


def git(command, **_):
    if "clone" in command:
        clones.append(os.path.exists(command[-1]))
        os.makedirs(command[-1], exist_ok=True)
        if len(clones) == 1:
            raise subprocess.CalledProcessError(128, "git")
    return subprocess.CompletedProcess(command, 0, stdout=emoji.TWEMOJI_COMMIT)


emoji.subprocess.run = git
emoji.fetch_twemoji(tempfile.mkdtemp(dir=sys.argv[2]))
assert clones == [False, False]
PY
    then ok "fetch-emoji.py tries a dropped download again"
    else bad "fetch-emoji.py does not try a dropped download again: $(tail -1 "$work/python")"; fi
elif [ -n "${CI:-}" ]; then bad "python3 not found; fetch-emoji.py not checked"
else echo "selftest: SKIP python3 not found"; fi

exit $status
