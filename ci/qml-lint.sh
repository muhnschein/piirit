#!/bin/sh
# Parse every .qml and .js of ours: app, test stubs, scripts of call and webxdc pages.
#
# Syntax only: qmllint can't resolve `Sailfish.Silica`. Qt 5.6 rules:
# rust/piirit-shim/tests/qml_syntax.rs.
#
# .js aren't all QML imports (qml/webxdc/catch.js: browser frame script), but
# all are parsed on phone; typo fails only there. qmllint parses JS too.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

if ! command -v qmllint >/dev/null 2>&1; then
    echo "qml-lint: FAIL (qmllint not found; install qtdeclarative5-dev-tools)" >&2
    exit 1
fi

count=0
status=0

# parse CHECKER DIR: every .qml and .js under DIR (read, not word-split: spaces in path).
# node: `vm.Script` = browser's plain script; `node --check` lets `export`, bare `return` pass.
parse() {
    checker=$1
    dir=$2
    before=$count
    while IFS= read -r file; do
        [ -n "$file" ] || continue
        count=$((count + 1))
        case $checker in
        node) node -e 'new (require("vm").Script)(require("fs").readFileSync(0, "utf8"))' <"$file" ;;
        *) "$checker" "$file" ;;
        esac || {
            echo "qml-lint: FAIL $file" >&2
            status=1
        }
    done <<EOF
$(find "$root/$dir" \( -name '*.qml' -o -name '*.js' \) | sort)
EOF
    if [ "$count" -eq "$before" ]; then
        echo "qml-lint: FAIL (nothing to parse in $dir -- did the tree move?)" >&2
        exit 1
    fi
}

parse qmllint qml
parse qmllint tests/silica-stubs

# Browser scripts: newer JavaScript than qmllint reads.
if command -v node >/dev/null 2>&1; then
    parse node rust/piirit-shim/src
    parse node tests/js
elif [ -n "${CI:-}" ]; then
    echo "qml-lint: FAIL (node not found)" >&2
    exit 1
else
    echo "qml-lint: SKIP page scripts (install nodejs)"
fi

[ "$status" -eq 0 ] && echo "qml-lint: ok ($count files)"
exit "$status"
