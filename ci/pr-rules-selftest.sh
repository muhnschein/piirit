#!/usr/bin/env bash
# Prove ci/pr-rules.sh fails the PRs AGENTS.md forbids and no others.
#
# Costly mistakes: a user-visible change released without its entry; every PR
# red for a rule it keeps.
set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script="$root/ci/pr-rules.sh"

if [[ ! -x "$script" ]]; then
    echo "selftest: FAIL $script is missing or not executable" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/with/changelog.d" "$work/without/changelog.d"
printf 'other\n- Entry.\n' >"$work/with/changelog.d/7.md"
# Another PR's entry: must not count as this one's.
printf 'other\n- Entry.\n' >"$work/without/changelog.d/8.md"

status=0
cases=0

# rules <pass|fail> <why> <title> <tree> <file names, one per line> [<word the message must hold>]
rules() {
    local want=$1 why=$2 title=$3 tree=$4 files=$5 word=${6:-} got code=pass
    cases=$((cases + 1))
    got=$(TITLE=$title NUMBER=7 "$script" --check "$work/$tree" <<<"$files" 2>&1) || code=fail
    if [[ "$code" != "$want" ]]; then
        echo "selftest: FAIL $why -- $code, wanted $want: $got" >&2
        status=1
    elif [[ -n "$word" && "$got" != *"$word"* ]]; then
        echo "selftest: FAIL $why -- message lacks \"$word\": $got" >&2
        status=1
    else
        echo "selftest: ok   $why"
    fi
    return 0
}

app=$'rust/piirit-shim/src/chat.rs\nrust/piirit-shim/tests/chat_model.rs'
fix="fix(chat): drafts survive a restart"

rules pass "a fix with its entry" "$fix" with "$app"$'\nchangelog.d/7.md'
rules fail "a fix to the app without an entry" "$fix" without "$app" changelog.d/7.md
rules fail "an entry left by an older wrong guess, not this PR's" "$fix" with "$app" changelog.d/7.md
rules fail "another PR's entry in the diff beside an older wrong guess" "$fix" with "$app"$'\nchangelog.d/8.md' changelog.d/7.md
rules fail "an entry this PR deletes" "$fix" without "$app"$'\nchangelog.d/7.md' changelog.d/7.md
rules fail "a feature in QML without an entry" "feat(gallery): pinch to zoom" without "qml/pages/GalleryPage.qml" changelog.d/7.md
rules fail "a speed-up in C glue without an entry" "perf(video): recode twice as fast" without "rust/piirit-video/csrc/recode.c" changelog.d/7.md
rules fail "a reworded translation without an entry" "fix(translations): German says Chat" without "translations/piirit-de.ts" changelog.d/7.md
rules fail "a new launcher icon without an entry" "feat(icon): rounder" without "icons/172x172/harbour-piirit.png" changelog.d/7.md
rules fail "a desktop entry change without an entry" "fix(share): Piirit takes pictures" without "harbour-piirit.desktop" changelog.d/7.md
rules pass "a fix to CI alone needs none" "fix(ci): leak check frees the tool cache" without $'ci/leak-check.sh\n.github/workflows/scheduled.yml'
rules pass "a fix to tests alone needs none" "fix(chat): race test waits for the model" without "rust/piirit-shim/tests/chat_send_race.rs"
rules pass "a refactor of the app needs none" "refactor(chat): model split in two" without "$app"
rules pass "a test PR touching a test hook in the app needs none" "test(chat): random event orders" without "$app"
rules pass "a merge train carries others' entries" "chore: merge train for the chat page fixes" without "$app"$'\nchangelog.d/8.md'
rules pass "a title without scope" "docs: BUILDING says how to fuzz" without "docs/BUILDING.md"
rules pass "Dependabot's submodule title" "build(video): bump third_party/ffmpeg from 3ceaa28 to 4dc54dc" without "third_party/ffmpeg"
rules pass "Dependabot's actions title" "ci: bump actions/checkout from 7.0.0 to 7.0.1" without ".github/workflows/ci.yml"

shape="type(scope): outcome"
rules fail "a title with no type" "Drafts survive a restart" with "$app" "$shape"
rules fail "a type AGENTS.md does not list" "feature(chat): drafts" with "$app" "$shape"
rules fail "a title with nothing after the colon" "fix(chat): " with "$app" "$shape"
rules fail "an empty scope" "fix(): drafts survive a restart" with "$app" "$shape"
rules fail "a capitalised type" "Fix(chat): drafts survive a restart" with "$app" "$shape"
rules fail "an empty title" "" with "$app" "$shape"
rules fail "a type not at the start" "WIP fix(chat): drafts survive a restart" with "$app" "$shape"

rules fail "CHANGELOG.md edited by a fix" "$fix" with $'CHANGELOG.md\nchangelog.d/7.md\nrust/piirit-shim/src/chat.rs' "only in a release"
rules fail "CHANGELOG.md edited by a chore that is no release" "chore: merge train" with "CHANGELOG.md" "only in a release"
rules pass "CHANGELOG.md edited by a release" "chore(release): 2.6.0" with $'CHANGELOG.md\nrpm/harbour-piirit.spec'
rules pass "a file only named like it" "docs: notes" with "store/CHANGELOG.md"

# unset_ <why> <variable>: a PR breaking no rule still fails without it.
unset_() {
    local why=$1 got
    cases=$((cases + 1))
    if got=$(env -u "$2" "$script" --check "$work/with" <<<"README.md" 2>&1); then
        echo "selftest: FAIL $why -- passed: $got" >&2
        status=1
    else
        echo "selftest: ok   $why"
    fi
    return 0
}
TITLE="docs: notes" NUMBER=7 unset_ "no title given" TITLE
TITLE="docs: notes" NUMBER=7 unset_ "no number given" NUMBER

# Whole script on real merge commits: the PR's side alone is judged. Own git
# config only: a signing or hook setting of the machine's fails the commits.
# These variables beat `-c user.email`.
unset GIT_AUTHOR_EMAIL GIT_COMMITTER_EMAIL mail FORK
git_() {
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null \
        git -C "$work/repo" -c user.name=t -c user.email="${mail:-noreply@anthropic.com}" "$@" >/dev/null
    return $?
}

# merged <pass|fail> <why> <shell changing the PR's side, run in the repo>
merged() {
    local want=$1 why=$2 change=$3 got code=pass
    cases=$((cases + 1))
    rm -rf "$work/repo" && mkdir -p "$work/repo/qml" "$work/repo/changelog.d"
    echo a >"$work/repo/README.md"
    echo a >"$work/repo/qml/Page.qml"
    # Second page: a merge reads an emptied qml/ as renamed, a conflict.
    echo a >"$work/repo/qml/Keep.qml"
    if ! { git_ init -q && git_ checkout -q -b base && git_ add . && git_ commit -qm base &&
        git_ checkout -q -b pr && (cd "$work/repo" && eval "$change") && git_ add -A && git_ commit -qm pr &&
        git_ checkout -q base && echo b >"$work/repo/qml/Other.qml" && git_ add . && git_ commit -qm other &&
        git_ merge -q --no-ff -m merge pr; }; then
        echo "selftest: FAIL $why -- could not build the merge commit" >&2
        status=1
        return 0
    fi
    got=$(cd "$work/repo" && TITLE="fix(chat): page" NUMBER=7 "$script" 2>&1) || code=fail
    if [[ "$code" = "$want" ]]; then
        echo "selftest: ok   $why"
    else
        echo "selftest: FAIL $why -- $code, wanted $want: $got" >&2
        status=1
    fi
    return 0
}

entry="printf 'other\n- Entry.\n' >changelog.d/7.md"
merged pass "the base's page is not the PR's change" "echo b >README.md"
merged fail "the PR's page, no entry" "echo b >qml/Page.qml"
merged pass "the PR's page with its entry" "echo b >qml/Page.qml; $entry"
merged fail "a page with a name git would quote" "echo b >qml/Päge.qml"
merged fail "a page renamed out of the app" "mkdir notes && git mv qml/Page.qml notes/page.md"

notes="docs: notes"
# addressed <pass|fail> <why> <author address> <committer address> [<address merging base into
# PR>]: PR's first commit has these. Not the PR's, made up: base's commits, the test merge.
addressed() {
    local want=$1 why=$2 author=$3 committer=$4 inner=${5:-noreply@anthropic.com} got code=pass repo="$work/repo"
    cases=$((cases + 1))
    rm -rf "$repo" && mkdir -p "$repo"
    if ! { git_ init -q && git_ checkout -q -b base && mail=desk@host.lan git_ commit -q --allow-empty -m base &&
        git_ checkout -q -b pr && mail=$committer git_ commit -q --allow-empty --author="t <$author>" -m first &&
        git_ commit -q --allow-empty -m second &&
        git_ checkout -q base && mail=desk@host.lan git_ commit -q --allow-empty -m other &&
        git_ checkout -q pr && mail=$inner git_ merge -q --no-ff -m main base && git_ commit -q --allow-empty -m last &&
        git_ checkout -q base && mail=desk@host.lan git_ commit -q --allow-empty -m newer &&
        mail=desk@host.lan git_ merge -q --no-ff -m merge pr; }; then
        echo "selftest: FAIL $why -- could not build the merge commit" >&2
        status=1
        return 0
    fi
    got=$(cd "$repo" && TITLE=$notes NUMBER=7 "$script" 2>&1) || code=fail
    if [[ "$code" != "$want" ]]; then
        echo "selftest: FAIL $why -- $code, wanted $want: $got" >&2
        status=1
    elif [[ "$code" = fail && ("$got" != *"address is not a noreply one"* || "$got" == *"$author"* || "$got" == *"$committer"*) ]]; then
        echo "selftest: FAIL $why -- wrong message, or it repeats the address: $got" >&2
        status=1
    else
        echo "selftest: ok   $why"
    fi
    return 0
}

ours=noreply@anthropic.com
addressed pass "noreply addresses; the base's own commits are not judged" "$ours" "$ours"
addressed pass "a person's GitHub noreply address, committed on GitHub" "1+t@users.noreply.github.com" noreply@github.com
addressed fail "an address git made of login and host name" desk@host.lan desk@host.lan
addressed fail "only the author's address made up" desk@host.lan "$ours"
addressed fail "only the committer's address made up" "$ours" desk@host.lan
addressed fail "only the merge of main into the PR made up" "$ours" "$ours" desk@host.lan
addressed fail "an address that only ends like ours" "desk.noreply@anthropic.com" "$ours"
addressed fail "an address that only starts like GitHub's" "t@users.noreply.github.com.host.lan" "$ours"

export FORK=true
addressed pass "a contributor's own address, from a fork" t@example.org t@example.org
merged fail "the other rules hold for a fork" "echo b >qml/Page.qml"
export FORK=false

# Shallow checkout (as fetch-depth: 2 makes): first commit out of sight, no silent pass.
addressed fail "the PR the shallow case is cut from" desk@host.lan desk@host.lan
cases=$((cases + 1))
git_ clone -q --depth 2 "file://$work/repo" "$work/shallow"
if got=$(cd "$work/shallow" && TITLE=$notes NUMBER=7 "$script" 2>&1) || [[ "$got" != *"shallow checkout"* ]]; then
    echo "selftest: FAIL a shallow checkout -- $got" >&2
    status=1
else
    echo "selftest: ok   a shallow checkout fails, says why"
fi

if [[ "$status" -eq 0 ]]; then
    echo "selftest: $cases cases passed"
fi
exit "$status"
