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

# parse CHECKER FILES (one a line; read, not word-split: spaces in path)
parse() {
    checker=$1
    while IFS= read -r file; do
        [ -n "$file" ] || continue
        count=$((count + 1))
        $checker "$file" || status=1
    done <<EOF
$2
EOF
}

parse qmllint "$(find "$root/qml" "$root/tests/silica-stubs" \( -name '*.qml' -o -name '*.js' \) | sort)"

# Browser scripts: newer JavaScript than qmllint reads.
if command -v node >/dev/null 2>&1; then
    parse "node --check" "$(find "$root/rust/piirit-shim/src" "$root/tests/js" -name '*.js' | sort)"
elif [ -n "${CI:-}" ]; then
    echo "qml-lint: FAIL (node not found)" >&2
    exit 1
else
    echo "qml-lint: SKIP page scripts (install nodejs)"
fi

if [ "$count" -eq 0 ]; then
    echo "qml-lint: FAIL (no .qml files found -- did the tree move?)" >&2
    exit 1
fi

[ "$status" -eq 0 ] && echo "qml-lint: ok ($count files)"
exit "$status"
