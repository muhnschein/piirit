#!/usr/bin/env bash
# Rules on PR itself (`rules` job, pr.yml): title, changelog entry, CHANGELOG.md
# left alone, noreply addresses. TITLE, NUMBER = the PR's; FORK = true: from a fork.
# Exit 1 if a rule is broken.
# Usage: ci/pr-rules.sh (PR: merge commit vs base) | --check TREE (names on stdin)
set -euo pipefail

types='feat|fix|perf|refactor|test|docs|ci|build|chore'

# File names on stdin, $1 = checkout holding the entry.
check() {
    local tree=$1 title number kind file app=0 changelog=0 entry=0 status=0
    title=$(printenv TITLE || true)
    number=$(printenv NUMBER || true)

    if [[ ! "$number" =~ ^[0-9]+$ ]]; then
        echo "pr-rules: NUMBER is not a PR number: $number"
        return 1
    fi
    if [[ "$title" =~ ^($types)(\([^()]+\))?:\ [^[:space:]] ]]; then
        kind=${BASH_REMATCH[1]}
    else
        echo "pr-rules: title is not \"type(scope): outcome\" with type one of ${types//|/, }: $title"
        return 1
    fi

    while IFS= read -r file; do
        case "$file" in
        qml/* | rust/*/src/* | rust/*/csrc/* | translations/* | icons/* | harbour-piirit.desktop) app=1 ;;
        "changelog.d/$number.md") entry=1 ;;
        CHANGELOG.md) changelog=1 ;;
        *) ;;
        esac
    done

    # Entry = this PR's own file: named in its diff (older wrong guess doesn't count), still there.
    [[ "$entry" -eq 1 && -f "$tree/changelog.d/$number.md" ]] || entry=0
    if [[ "$kind" =~ ^(feat|fix|perf)$ && "$app" -eq 1 && "$entry" -eq 0 ]]; then
        echo "pr-rules: a $kind that changes the app needs a new changelog.d/$number.md (format: scripts/changelog-draft.sh). Nothing a user sees changed? Then the title's type is refactor, test or chore."
        status=1
    fi

    if [[ "$changelog" -eq 1 && ! "$title" =~ ^chore\(release\): ]]; then
        echo "pr-rules: CHANGELOG.md changes only in a release (chore(release): ...). An entry goes in changelog.d/$number.md."
        status=1
    fi
    return "$status"
}

# PR's own commits, HEAD = merge commit. git without an identity makes one of login and host
# name, public for good once merged. Address not repeated in the public log.
authors() {
    local commits hash who mail status=0
    if [[ "$(git rev-parse --is-shallow-repository)" != false ]]; then
        echo "pr-rules: shallow checkout hides the PR's commits (fetch-depth: 0)"
        return 1
    fi
    commits=$(git log --format='%h author %ae%n%h committer %ce' HEAD^1..HEAD^2) || return 1
    while read -r hash who mail; do
        case "$mail" in
        noreply@anthropic.com | noreply@github.com | ?*@users.noreply.github.com) ;;
        *)
            echo "pr-rules: commit $hash: $who address is not a noreply one"
            status=1
            ;;
        esac
    done <<<"$commits"
    [[ "$status" -eq 0 ]] || echo "pr-rules: set git user.name and user.email to a noreply address, then rewrite these commits"
    return "$status"
}

if [[ "${1:-}" = --check ]]; then
    check "$2"
    exit $?
fi

# PR checkout = merge commit: first parent = base, so this is the PR's change.
# quotePath off: else `qml/Päge.qml` prints quoted, escaped, matching nothing.
files=$(git -c core.quotePath=false diff --no-renames --name-only HEAD^1 HEAD)
root=$(git rev-parse --show-toplevel)
status=0
check "$root" <<<"$files" || status=1
# A contributor's address is their own choice.
[[ "${FORK:-}" = true ]] || authors || status=1
exit "$status"
