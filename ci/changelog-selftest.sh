#!/usr/bin/env bash
# Prove scripts/changelog-draft.sh groups and orders entries, refuses bad
# files, and passes the repo's own changelog.d/.
#
# Costly mistakes: an entry silently missing from release notes, or a bad
# file that only shows at release.
set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/scripts/changelog-draft.sh"

if [[ ! -x "$script" ]]; then
    echo "selftest: FAIL $script is missing or not executable" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

status=0
cases=0

ok() { echo "selftest: ok   $1"; }
bad() {
    echo "selftest: FAIL $1" >&2
    status=1
}

# prints <why> <want>: entries in "$work/d" print exactly <want>.
prints() {
    local why=$1 want=$2 got
    cases=$((cases + 1))
    if ! got=$("$script" "$work/d" 2>&1); then
        bad "$why -- failed: $got"
    elif [[ "$got" != "$want" ]]; then
        bad "$why -- got:"$'\n'"$got"$'\n'"wanted:"$'\n'"$want"
    else
        ok "$why"
    fi
}

# refuses <why> <name> <content>: that file alone fails, naming the file.
refuses() {
    local why=$1 name=$2 content=$3 got
    cases=$((cases + 1))
    rm -rf "$work/d" && mkdir "$work/d"
    printf '%s' "$content" >"$work/d/$name"
    if got=$("$script" "$work/d" 2>&1); then
        bad "$why -- accepted, printed: $got"
    elif [[ "$got" != *"$name"* ]]; then
        bad "$why -- message does not name $name: $got"
    else
        ok "$why"
    fi
}

mkdir "$work/d"
printf 'other\n- Ten.\n' >"$work/d/10.md"
printf 'new\n\n- **Nine:** two\n  lines.\n\n' >"$work/d/9.md"
printf 'other\n- Eight.\n' >"$work/d/8.md"
printf 'new\n- Eleven.\n' >"$work/d/11.md"
prints "groups new before other, PR numbers in numeric order" "**What's new**

- **Nine:** two
  lines.
- Eleven.

**Other changes**

- Eight.
- Ten."

rm "$work/d/9.md" "$work/d/11.md"
prints "no new entries: no What's new heading" "**Other changes**

- Eight.
- Ten."

rm "$work/d/8.md" "$work/d/10.md"
printf 'new\n- Only.\n' >"$work/d/5.md"
prints "no other entries: no Other changes heading" "**What's new**

- Only."

rm "$work/d/5.md"
prints "empty dir prints nothing" ""
rmdir "$work/d"
prints "no dir prints nothing" ""

refuses "first line neither new nor other" 3.md $'fixed\n- Entry.\n'
refuses "no entry after first line" 3.md $'other\n\n'
refuses "entry not a list item" 3.md $'other\nEntry.\n'
refuses "name not a PR number" fix-chat.md $'other\n- Entry.\n'
refuses "name without .md" 3 $'other\n- Entry.\n'

cases=$((cases + 1))
if got=$("$script" 2>&1); then
    ok "repo's own changelog.d/ is valid"
else
    bad "repo's own changelog.d/: $got"
fi

if [[ "$status" -eq 0 ]]; then
    echo "selftest: all $cases cases pass"
fi
exit "$status"
