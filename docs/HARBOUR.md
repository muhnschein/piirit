# Harbour

Target: [Jolla's Harbour store](https://harbour.jolla.com). Validator fail = rejection; name, install paths, linker flags costly to change later. So `ci/harbour-check.sh` = mandatory gate, every PR.

## The two checks

| | `ci/harbour-check.sh` | `sfdk check -s harbour` |
|---|---|---|
| Runs | every PR (`ci.yml`) | RPM built (`rpm.yml`) |
| Reads | source tree | built package |
| Needs | rpm, file, binutils, host build | Sailfish SDK, minutes |
| Authority | no | **yes** |

- `sfdk check` = Jolla's `rpmvalidation.sh` on RPM via `ci/harbour-validate-rpm.sh`; decides. Source check: sfdk can't run every push; PR fix cheaper than intake.
- `sfdk check` runs after artifact upload; waived blockers don't fail it (rejected package still worth phone-testing; workflow red for known reason stops being read). Anything not in `ci/harbour/waivers.conf` fails.
- Gate alive: `rpm.yml` then runs it, waivers off, over 2.2.0 (Harbour rejected: bundled server in `/usr/libexec`); must still fail on that. Quiet validator, missing tool = red, not silent pass.
- `ci/harbour/` = validator's allow-lists, verbatim via `scripts/update-harbour-rules.sh`; nothing watches upstream: rerun script before a submission. `ci/harbour-check.sh` reimplements logic around them from `rpmvalidation.sh`.

## What the source check covers

Check IDs = Jolla's.

- **Naming** (1.1): `harbour-` prefix, lowercase. Version: digits, periods. Release: digits, `_`, periods, incl. `rpm.yml` stamp. Harbour arches only.
- **Layout** (1.2): `%files` per device arch in 4 permitted locations. `.desktop`, binary present. Nothing under `/home`, no debug dirs, no world/group-writable, setuid, setgid.
- **.desktop** (1.3): non-empty `Name=`. `Exec=`, `Icon=` = package name. `Type=Application`. `X-Nemo-Application-Type=silica-qt5`. `[X-Sailjail]`, never `[Sailjail]` or empty.
- **Sailjail** (1.4): 4 allowed keys only. `OrganizationName`, `ApplicationName` vs regex, reserved names. Permissions whitelisted. `ExecDBus` = `Exec`.
- **Icons** (1.5): 4 sizes, real PNGs, pixel dims = dir names.
- **QML** (1.6): imports vs allow-list, blocked prefixes. No absolute imports. Relative imports resolve in installed tree. No ELF outside 3 allowed places: binary, `*.so` under `/usr/share/<NAME>/lib/`, executables under `/usr/share/<NAME>/libexec/`.
- **Binary** (1.6.1, 1.7): linked libs allowed. Links `__libc_start_main`. **Exports `main()` dynamic** (below). Symbol *version* (SDK's) visible only in built RPM.
- **RPM metadata** (1.8): no `Vendor:`, `Provides:`, `Obsoletes:`, `Conflicts:`, `Recommends:`, `Suggests:`, `Supplements:`, `Enhances:`. `Requires:` unversioned, allowed. No scriptlets/triggers. `libsailfishapp-launcher` iff `sailfish-qml` launcher. `qt5-qtdeclarative-import-xmllistmodel` if `QtQuick.XmlListModel` imported.
- **Runtime** (2.1, 2.5, 2.6): no hardcoded `/home/nemo`, `/home/defaultuser`. Data path spelled as sandbox grant. Nothing written to installed path.

`ci/harbour-check-selftest.sh` breaks each rule in throwaway copy, asserts check names it: "ok"-only gate looks like one that stopped looking.

## The SDK version

- Validator expects `__libc_start_main@GLIBC_2.34` (glibc 2.34 merged libpthread, libdl into libc, re-versioned symbol); only 5.x SDK glibc has it. Since sailfishos/sdk-harbour-rpmvalidator c7ae148 (2026-09-06, JB#65087): older version (`@GLIBC_2.17` on aarch64, 4.x SDK) = warning, not rejection; no `__libc_start_main` at all = error.
- `rpm.yml` default **5.2.0.15** (Jolla Phone baseline): deliberate floor (`PROJECT.md`), not Harbour's.

## Exporting `main()`

- Silica binary must export `main()`: `silica-qt5` booster (mapplauncherd) `dlopen()`s it, looks up dynamically. C++: `Q_DECL_EXPORT`. Rust: none; `fn main` only in `.symtab`, stripped for package. `rust/piirit-app/build.rs` passes `--dynamic-list` → `main` in `.dynsym`.
- Stripping = `strip = "symbols"` (`--strip-all`) in `rust/Cargo.toml` `[profile.release]`; rpmbuild doesn't (BUILDING.md, "What a package weighs"). `.dynsym` survives: why export goes there.
- `--dynamic-list`, not `--export-dynamic-symbol` (binutils 2.35, maybe not in SDK) or `--export-dynamic` (exports all).

## The media plugin

- `libpiirit.so` = H.264 encoder for video calls, at `/usr/share/harbour-piirit/lib/gmp-piirit/1.0/` beside `piirit.info` Gecko finds it by. `/usr/share/<name>/lib/` = only place for shared libraries; links only libc, libm, libstdc++, libgcc_s; x264 built in. No waiver.
- Validator warns "...then the rpath must be set accordingly": binary doesn't link it, no rpath. Gecko loads full path in own `plugin-container` (in app sandbox), dir from `MOZ_GMP_PATH` set before Gecko starts (`prepare_media_plugins`, `rust/piirit-shim/src/call_host.rs`). Env vars: Harbour silent.
- Speech engine (voice to text): `libpiirit-speech-v8.so`, `-v82.so` at `/usr/share/harbour-piirit/lib/speech/` (with `ggml-silero-v5.1.2.bin`, speech detector model: data, not code), same rules: links only libc, libm, libstdc++, libgcc_s, ld-linux; whisper.cpp, ggml inside, hidden. App `dlopen()`s full path, no rpath; same validator warning, no waiver. No libgomp (not allowed): built without OpenMP.
- Web engine: app `dlopen()`s allowed `libsailfishwebengine.so.1` by soname at first web page (`rust/piirit-shim/src/web_profile.rs`), not in NEEDED: linked, libxul maps at start. Spec's `Requires: sailfish-components-webview-qt5` brings it.
- Notification hints: `libnemonotifications-qt5.so.1`, already loaded by QML plugin, looked up by soname (`rust/piirit-shim/src/notification_hints.rs`), not in NEEDED. One symbol, `setHintValue`: not callable from QML.

## Waivers

- `ci/harbour/waivers.conf`: knowingly broken rules, one line + reason each. Every entry = submission blocker, so nothing fixable there.
- Line: `<check id> <subject glob> <message glob>`. Source check matches id + subject; RPM check subject *and* message: one known error on one path, not all (setuid or dynamic link on bundled server still fails).
- Waiver matching nothing fails check: can't outlive what it excuses.
- None today.

## QtWidgets, and the vendored qmetaobject

- `qmetaobject-rs` builds QML engine on `QApplication` (QtWidgets, Harbour-banned; Silica uses `QGuiApplication`); no upstream off switch. App needs only `exec()`, `quit()`: `QGuiApplication` has both.
- `third_party/qmetaobject` = upstream 0.2.10 + `third_party/qmetaobject.patch`: 3 lines for this (include, member type, constructor), plus `single_shot` keeping sub-second waits (BUILDING.md Lints). Upstream fix: feature flag picking app class, would serve every Sailfish qmetaobject app; until then fork rebases clean.
- `qttypes` always passes `-lQt5Widgets`; no second fork: `rust/piirit-app/build.rs` links `--as-needed` (drops unreferenced libs), works only since patch removed last reference.
- `ci/vendor-check.sh`: crates.io tarball + patch must equal vendored tree exactly. Crate `tests/` not vendored, dropped both sides: 1,200 lines cargo never builds; CodeQL would flag high-severity in uncompiled code.
- `#[derive(QObject)]` = stock CodeQL "Access of invalid pointer" (`rust/access-invalid-pointer`) on derive line, struct with `qt_signal!` only: `qmetaobject_impl` takes signal's field offset as `&(*null).field` (old `offset_of` hack; no memory read). Not our code. Our copy of query (`.github/codeql/rust-queries/`, same id) drops sinks inside derive-written `impl qmetaobject::QObject` only; hand-written code, other macros still reported. Test `.github/codeql/rust-queries-tests/` plants real bugs beside a derive; `codeql.yml` runs it.

## The bundled core

Blocker until sailfishos/sdk-harbour-rpmvalidator#189, merged 2026-11-12 (Harbour rejected 2.2.0 on it). Whether Harbour intake runs that validator yet: unknown until next submission.

- `deltachat-rpc-server` = static ELF executable, subprocess, JSON-RPC over stdio. At `/usr/share/harbour-piirit/libexec/` (`BUNDLED_SERVER`, `rust/piirit-shim/src/core.rs`; `ci/packaging-lint.sh` keeps spec equal).
- sailfishos/sdk-harbour-rpmvalidator#189 allows ELF under `/usr/share/<NAME>/libexec/` if `file` says executable (`.so` there = error), and executable bit there. Jolla: right place is this one, not `/usr/libexec/<NAME>/` (where 2.2.0 had it).
- `ci/harbour/UPSTREAM` pins validator master with #189; `ci/harbour-check.sh` 1.6.7 mirrors it.
- Validator before sailfishos/sdk-harbour-rpmvalidator#189: 3 errors on server (path, ELF location, executable bit).

| Core option | Current API? | Buildable here? |
|---|---|---|
| `libdeltachat.so` (C interface) | **no, being deprecated** | yes: C ABI spans compiler gap |
| `deltachat-jsonrpc` crate, in-process | yes | **no**: needs Rust 1.89, SDK 1.75; Rust won't mix compilers |
| `deltachat-rpc-server` subprocess *(today)* | **yes, upstream recommends** | yes |

- Upstream: `libdeltachat` "is going to be deprecated and only exists because Android, iOS and Ubuntu Touch are still using it"; new projects: JSON-RPC.
- `.so` rename passes validator, but README calls it circumvention; such apps removed even after approval. Not an option.
