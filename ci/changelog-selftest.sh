#!/usr/bin/env bash
# Prove scripts/changelog-draft.sh groups and orders entries, refuses bad
# files, passes the repo's own changelog.d/, and CHANGELOG.md has no
# Unreleased section left for an entry to hide in.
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
printf 'new\n- Eleven.\n- Eleven again.\n' >"$work/d/11.md"
prints "groups new before other, PR numbers in numeric order" "**What's new**

- **Nine:** two
  lines.
- Eleven.
- Eleven again.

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

cases=$((cases + 1))
rmdir "$work/d"
if got=$("$script" "$work/d" 2>&1); then
    bad "missing dir named on command line -- accepted: $got"
else
    ok "missing dir named on command line fails"
fi

refuses "first line neither new nor other" 3.md $'fixed\n- Entry.\n'
refuses "no entry after first line" 3.md $'other\n\n'
refuses "entry not a list item" 3.md $'other\nEntry.\n'
refuses "name not a PR number" fix-chat.md $'other\n- Entry.\n'
refuses "name without .md" 3 $'other\n- Entry.\n'
refuses "name only .md" .md $'other\n- Entry.\n'
refuses "leading zero: second name for one PR" 03.md $'other\n- Entry.\n'
refuses "later line neither entry nor continuation" 3.md $'other\n- A.\nnew\n- B.\n'
refuses "blank line between entries" 3.md $'other\n- A.\n\n- B.\n'
refuses "dash without space" 3.md $'other\n-A.\n'
refuses "dash and space, no text" 3.md $'other\n- \n'
refuses "Windows line ends" 3.md $'other\n- Entry.\r\n'
refuses "continuation indented one space" 3.md $'other\n- Two\n lines.\n'
refuses "first entry line indented" 3.md $'other\n  - Entry.\n'
refuses "name with a space" "3 4.md" $'other\n- Entry.\n'

cases=$((cases + 1))
rm -rf "$work/d" && mkdir -p "$work/d/3.md"
if got=$("$script" "$work/d" 2>&1); then
    bad "directory among entries -- accepted: $got"
elif [[ "$got" != *"3.md: not a file"* ]]; then
    bad "directory among entries -- unclear message: $got"
else
    ok "directory among entries fails"
fi

cases=$((cases + 1))
if ! got=$("$script" 2>&1); then
    bad "repo's own changelog.d/: $got"
elif [[ "$got" != "$("$script" "$root/changelog.d" 2>/dev/null)" ]]; then
    bad "default dir is not changelog.d/"
else
    ok "repo's own changelog.d/ is valid"
fi

cases=$((cases + 1))
if grep -qi '^## unreleased' "$root/CHANGELOG.md"; then
    bad "CHANGELOG.md has an Unreleased section; entries go in changelog.d/, release-notes.sh never prints it"
else
    ok "CHANGELOG.md has no Unreleased section"
fi

if [[ "$status" -eq 0 ]]; then
    echo "selftest: all $cases cases pass"
fi
exit "$status"
