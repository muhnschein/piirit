#!/bin/sh
# Static checks on what decides RPM install and launcher. BuildRequires need the
# SDK (docs/BUILDING.md).
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
status=0
ran=0

# PACKAGING_LINT_STRICT=1: missing tool fails. CI sets it.
strict=${PACKAGING_LINT_STRICT:-0}
skip() {
    # POSIX sh: no `local`; these names are unique in file.
    tool=$1
    hint=$2
    if [ "$strict" = 1 ]; then
        echo "packaging-lint: FAIL $tool is not installed ($hint) (strict mode)" >&2
        status=1
    else
        echo "packaging-lint: SKIP $tool ($hint)"
    fi
    return 0
}

if command -v rpmspec >/dev/null 2>&1; then
    ran=$((ran + 1))
    # -P expands and parses only; BuildRequires are SDK's.
    if rpmspec -P "$root/rpm/harbour-piirit.spec" >/dev/null; then
        echo "packaging-lint: rpm/harbour-piirit.spec parses"
    else
        echo "packaging-lint: FAIL rpm/harbour-piirit.spec does not parse" >&2
        status=1
    fi
    # App finds bundled server only at BUNDLED_SERVER; spec moved alone = app without core.
    # Buildroot: rpm <4.20 `.../BUILDROOT/<name>-<v>-<r>.<arch>`, newer `.../BUILDROOT`.
    installed=$(rpmspec -P --target aarch64 "$root/rpm/harbour-piirit.spec" 2>/dev/null |
        sed -e ':a' -e '/\\$/{N;s/\\\n[[:space:]]*/ /;ta' -e '}' |
        sed -n 's#^install .*/deltachat-rpc-server .*/BUILDROOT\(/harbour-piirit-[^/ ]*\)\{0,1\}\(/[^ ]*\)$#\2#p')
    wanted=$(sed -n 's/^pub const BUNDLED_SERVER: &str = "\(.*\)";$/\1/p' \
        "$root/rust/piirit-shim/src/core.rs")
    if [ -n "$installed" ] && [ "$installed" = "$wanted" ]; then
        echo "packaging-lint: spec installs deltachat-rpc-server where the app looks ($wanted)"
    else
        echo "packaging-lint: FAIL spec installs deltachat-rpc-server at '$installed'," \
             "BUNDLED_SERVER (rust/piirit-shim/src/core.rs) is '$wanted'" >&2
        status=1
    fi
else
    skip rpmspec "install rpm"
fi

# SDK's rpm expands macros in comments (newer host rpm doesn't): `%build`
# becomes the build preamble, starting `LANG=C`, read as a tag ("Unknown tag").
# Host rpmspec parses it fine; only a direct check catches it.
ran=$((ran + 1))
bare=$(awk '/^[[:space:]]*#/ {
        stripped = $0
        gsub(/%%/, "", stripped)
        if (stripped ~ /%/) printf "%s:%d: %s\n", FILENAME, FNR, $0
    }' "$root/rpm/harbour-piirit.spec")
if [ -z "$bare" ]; then
    echo "packaging-lint: spec comments escape their macros"
else
    echo "$bare" >&2
    echo "packaging-lint: FAIL a spec comment has an unescaped % (write %%)" >&2
    status=1
fi

if command -v desktop-file-validate >/dev/null 2>&1; then
    ran=$((ran + 1))
    # Sailfish keys are not freedesktop: each expected warning named;
    # anything else fails.
    out=$(desktop-file-validate "$root/harbour-piirit.desktop" 2>&1 |
        grep -v 'value "silica-qt5" for key "X-Nemo-Application-Type"' |
        grep -v 'key "X-Nemo-Application-Type" .* is not known' || true)
    if [ -z "$out" ]; then
        echo "packaging-lint: harbour-piirit.desktop valid"
    else
        echo "$out" >&2
        echo "packaging-lint: FAIL harbour-piirit.desktop" >&2
        status=1
    fi
else
    skip desktop-file-validate "install desktop-file-utils"
fi

# Build must be distinguishable: spec pins Version/Release, mb2 -X means no git.
# Without a stamp every build is harbour-piirit-0.1.0-1, and `rpm -U` refuses
# it.
ran=$((ran + 1))
if grep -q '^Release:' "$root/rpm/harbour-piirit.spec" &&
    ! grep -q 'sed -i "s/\^Release:' "$root/.github/workflows/rpm.yml"; then
    echo "packaging-lint: FAIL the rpm workflow no longer stamps Release, so" \
         "every build would be the same NEVRA and refuse to install over" \
         "the last" >&2
    status=1
else
    echo "packaging-lint: the rpm workflow stamps a unique Release"
fi

# Rehearsal = "publishes nothing": dispatched with a version or on a v* tag, the
# release job's other conditions hold.
ran=$((ran + 1))
release_if=$(sed -n '/^  release:/,/^    steps:/s/^    if: //p' "$root/.github/workflows/rpm.yml")
case "$release_if" in
    "\${{ !inputs.rehearse && ("*") }}") echo "packaging-lint: a rehearsal can't publish a release" ;;
    *) echo "packaging-lint: FAIL rpm.yml's release job may run in a rehearsal: if: $release_if" >&2
       status=1 ;;
esac

# nextest skips doctests silently, so `cargo test --doc` runs beside it.
# Comments are stripped first: a Makefile comment saying "--doc" would satisfy
# the check.
ran=$((ran + 1))
doc_missing=""
for file in .github/workflows/ci.yml Makefile; do
    commands=$(grep -v '^[[:space:]]*#' "$root/$file")
    if printf '%s\n' "$commands" | grep -q 'nextest run' &&
        ! printf '%s\n' "$commands" | grep -q 'test .*--doc'; then
        doc_missing="$doc_missing $file"
    fi
done
if [ -n "$doc_missing" ]; then
    echo "packaging-lint: FAIL nextest runs the suite in$doc_missing without" \
         "\`cargo test --doc\` beside it, so doctests would silently stop" \
         "running" >&2
    status=1
else
    echo "packaging-lint: doctests run wherever nextest does"
fi

# No retries (AGENTS.md): second-try pass = defect; a retry hides it as FLAKY.
ran=$((ran + 1))
retried=$( {
    grep -nE '^[^#]*retries' "$root/rust/.config/nextest.toml" /dev/null |
        grep -vE ':[[:space:]]*retries[[:space:]]*=[[:space:]]*0[[:space:]]*(#.*)?$'
    grep -nE -- '--retries|NEXTEST_RETRIES' "$root/Makefile" \
        "$root"/.github/workflows/*.yml "$root"/ci/*.sh "$root"/scripts/*.sh |
        grep -v '/ci/packaging-lint.sh:'
} || true)
if [ -z "$retried" ]; then
    echo "packaging-lint: no test is retried"
else
    echo "$retried" >&2
    echo "packaging-lint: FAIL tests are retried; fix the flaky test instead" >&2
    status=1
fi

# Runner image may drop AGENT_TOOLSDIRECTORY: bare, the tool cache stays and
# disk runs short. Defaulted like rpm.yml's.
ran=$((ran + 1))
# shellcheck disable=SC2016 # the workflow's text, not ours.
bare=$(grep -n -e '"\$AGENT_TOOLSDIRECTORY"' -e '\${AGENT_TOOLSDIRECTORY}"' \
    "$root"/.github/workflows/*.yml || true)
if [ -z "$bare" ]; then
    echo "packaging-lint: workflows default AGENT_TOOLSDIRECTORY"
else
    echo "$bare" >&2
    echo "packaging-lint: FAIL bare AGENT_TOOLSDIRECTORY; write" \
         "\"\${AGENT_TOOLSDIRECTORY:-/opt/hostedtoolcache}\"" >&2
    status=1
fi

# A release is rebuilt on build-in-container.sh's default SDK; rpm.yml's must be it.
ran=$((ran + 1))
# shellcheck disable=SC2016 # the scripts' text, not ours.
rebuild_sdk=$(sed -n 's/^sfos=\${1:-\([0-9.]*\)}$/\1/p' "$root/scripts/build-in-container.sh")
if [ -n "$rebuild_sdk" ] &&
    grep -qF "SFOS: \${{ inputs.sfos_version || '$rebuild_sdk' }}" "$root/.github/workflows/rpm.yml" &&
    grep -qF "default: \"$rebuild_sdk\"" "$root/.github/workflows/rpm.yml"; then
    echo "packaging-lint: rpm.yml's default SDK is the one a release is rebuilt on ($rebuild_sdk)"
else
    echo "packaging-lint: FAIL rpm.yml's default SDK is not build-in-container.sh's" \
         "'${rebuild_sdk:-?}', which a release is rebuilt on" >&2
    status=1
fi

# About shows piirit-shim's CARGO_PKG_VERSION, the RPM the spec's Version: every
# workspace crate must equal it.
ran=$((ran + 1))
spec_version=$(sed -n 's/^Version:[[:space:]]*//p' "$root/rpm/harbour-piirit.spec")
members=$(sed -n '/^members = \[/,/^]/s/^[[:space:]]*"\([^"]*\)".*/\1/p' "$root/rust/Cargo.toml")
drift=""
for crate in $members; do
    crate_version=$(sed -n '/^\[package]/,/^\[/s/^version = "\(.*\)"$/\1/p' \
        "$root/rust/$crate/Cargo.toml" 2>/dev/null || true)
    [ "$crate_version" = "$spec_version" ] || drift="$drift rust/$crate:${crate_version:-?}"
done
if [ -n "$spec_version" ] && [ -n "$members" ] && [ -z "$drift" ]; then
    echo "packaging-lint: every crate is at the spec's Version ($spec_version)"
else
    echo "packaging-lint: FAIL crate versions differ from the spec's Version" \
         "'$spec_version':${drift:- no workspace members found}" >&2
    status=1
fi

# mb2 takes package name from dir (rpm/<that>.spec). build-in-container.sh mounts
# checkout at a path it chooses: that name and spec's must agree, or build
# stops before rpmbuild.
ran=$((ran + 1))
spec_base=$(basename "$(find "$root/rpm" -maxdepth 1 -name '*.spec' | sort | head -1)" .spec)
# shellcheck disable=SC2016 # $home is the script's text, not ours.
builddir=$(sed -n 's|^builddir="\$home/\([^"]*\)".*|\1|p' \
    "$root/scripts/build-in-container.sh" | head -1)
if [ "$spec_base" = "$builddir" ]; then
    echo "packaging-lint: the container build runs in a directory named for the spec"
else
    echo "packaging-lint: FAIL scripts/build-in-container.sh mounts the checkout as" \
         "'$builddir' but the spec is rpm/$spec_base.spec; mb2 would not find it" >&2
    status=1
fi

# Catalogs regenerated and compared, not eyeballed: a missing qsTr() entry is
# invisible until someone translates.
if command -v lupdate >/dev/null 2>&1 || command -v lupdate-qt5 >/dev/null 2>&1; then
    ran=$((ran + 1))
    # .ts only: `make translations` leaves .qm beside them, not lupdate's.
    fresh_dir=$(mktemp -d)
    cp "$root"/translations/*.ts "$fresh_dir/"
    stale=""
    if "$root/scripts/update-translations.sh" "$fresh_dir" >/dev/null 2>&1; then
        for catalog in "$root"/translations/*.ts; do
            name=$(basename "$catalog")
            diff -q "$catalog" "$fresh_dir/$name" >/dev/null || stale="$stale $name"
        done
    else
        stale=" (lupdate failed)"
    fi
    if [ -z "$stale" ]; then
        echo "packaging-lint: every translations/*.ts is up to date"
    else
        echo "packaging-lint: FAIL stale catalog(s):$stale; run scripts/update-translations.sh" >&2
        status=1
    fi
    rm -rf "$fresh_dir"
else
    skip lupdate "install qttools5-dev-tools"
fi

# Must compile: lrelease runs on SDK minutes into build. Every warning is an
# untranslated string on the phone.
if command -v lrelease >/dev/null 2>&1 || command -v lrelease-qt5 >/dev/null 2>&1; then
    ran=$((ran + 1))
    qm_dir=$(mktemp -d)
    if out=$("$root/scripts/release-translations.sh" "$qm_dir" 2>&1) &&
        ! echo "$out" | grep -qi 'warning'; then
        echo "packaging-lint: every translations/piirit-*.ts compiles cleanly"
    else
        echo "$out" >&2
        echo "packaging-lint: FAIL a catalog does not compile cleanly with lrelease" >&2
        status=1
    fi
    rm -rf "$qm_dir"
else
    skip lrelease "install qttools5-dev-tools"
fi

# Every docs/<name>.md a comment or doc points at must exist.
ran=$((ran + 1))
missing=$(grep -rhoE 'docs/[A-Za-z0-9_-]+\.md' "$root" \
        --include='*.rs' --include='*.qml' --include='*.js' --include='*.sh' \
        --include='*.yml' --include='*.toml' --include='*.md' --include='*.spec' \
        --include='.gitignore' --include='Makefile' --include='*.conf' \
        --exclude-dir=.git --exclude-dir=target --exclude-dir=vendor \
        --exclude-dir=third_party |
    sort -u | while read -r ref; do
        [ -f "$root/$ref" ] || echo "  $ref"
    done)
if [ -z "$missing" ]; then
    echo "packaging-lint: every docs/*.md referenced exists"
else
    echo "$missing" >&2
    echo "packaging-lint: FAIL these documents are referenced but do not exist; repoint or restore them" >&2
    status=1
fi

if command -v shellcheck >/dev/null 2>&1; then
    ran=$((ran + 1))
    if shellcheck "$root"/ci/*.sh "$root"/scripts/*.sh; then
        echo "packaging-lint: shell scripts clean"
    else
        echo "packaging-lint: FAIL shellcheck" >&2
        status=1
    fi
else
    skip shellcheck "install shellcheck"
fi

if [ "$ran" -eq 0 ]; then
    echo "packaging-lint: FAIL (no checker was available; this job proves nothing)" >&2
    exit 1
fi

exit "$status"
