#!/bin/sh
# Prints next release's changelog entries from changelog.d/, grouped as in
# CHANGELOG.md; release prep condenses them into the version's section
# (docs/BUILDING.md, "Cutting a release").
#
#     scripts/changelog-draft.sh [dir]          # default changelog.d/
#
# One file per PR, `<PR number>.md`: first line `new` or `other`, then its
# `- ` entries (continuation lines indented). Own file per PR: parallel PRs
# never conflict. Bad file fails (CI runs this on every PR); no dir = none.
set -euf

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
dir=${1:-$root/changelog.d}
if [ ! -e "$dir" ] && [ $# -eq 0 ]; then
    exit 0
fi
[ -d "$dir" ] || { echo "changelog-draft: $dir is not a directory" >&2; exit 1; }

fail() {
    echo "changelog-draft: $1: $2" >&2
    exit 1
}

cr=$(printf '\r')
new=""
other=""
names=$(find "$dir" -mindepth 1 -maxdepth 1 -exec basename {} \; | sort -n)
# Newline-split only: a name with spaces stays one name.
IFS='
'
for name in $names; do
    number=${name%.md}
    case $name in *.md) ;; *) fail "$name" "name must be <PR number>.md" ;; esac
    case $number in '' | 0* | *[!0-9]*) fail "$name" "name must be <PR number>.md" ;; *) ;; esac
    file="$dir/$name"
    [ -f "$file" ] || fail "$name" "not a file"
    ! grep -q "$cr" "$file" || fail "$name" "has Windows line ends (CR)"
    kind=$(sed -n 1p "$file")
    # Leading blank lines off; $(...) drops trailing ones.
    body=$(sed 1d "$file" | sed '/[^[:space:]]/,$!d')
    case $body in "- "*) ;; *) fail "$name" "entry after first line must start with \"- \"" ;; esac
    if printf '%s\n' "$body" | grep -qv '^- [^[:space:]]\|^  [^[:space:]]'; then
        fail "$name" "every line must be \"- \" entry or indented continuation, no blank lines"
    fi
    case $kind in
    new) new="$new$body
" ;;
    other) other="$other$body
" ;;
    *) fail "$name" "first line must be \"new\" or \"other\", not \"$kind\"" ;;
    esac
done

if [ -n "$new" ]; then
    printf '**What'\''s new**\n\n%s' "$new"
    [ -z "$other" ] || echo
fi
if [ -n "$other" ]; then
    printf '**Other changes**\n\n%s' "$other"
fi
