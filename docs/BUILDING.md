# Building, testing, and packaging

Standard: [clove](https://github.com/muhnschein/clove) §9: pinned toolchain, pedantic lints, CI-parity `make` targets, tests driving real binaries.

## Toolchains

- `rust-toolchain.toml` pins 1.101.0 (reproducible lints). Device floor **1.75.0** (CI `msrv`, warnings denied). rustup only; SDK cargo ignores pin.
- FFmpeg, x264, whisper.cpp = submodules in `third_party/`, built by `rust/piirit-video` and `rust/piirit-speech` build.rs; fresh clone needs them first:

```sh
git submodule update --init --depth 1
```

- Phone only: Android's graphics libraries keep thread-locals where glibc starts binary's. Zeroed filler lies there (`rust/piirit-app/src/thread_slots.rs`); `scripts/check-thread-slots.sh` fails test and RPM build if link order moves it.
- `rust/Cargo.lock` stays **v3** (v4 since cargo 1.78; SDK cargo 1.75 can't read). Modern `cargo update` rewrites silently; `ci/check-lockfile.sh` catches. Refreshing: hold `getrandom` 0.3.3, `wasi` 0.14.2, `ahash` 0.8.12 (`cargo update --precise`); later ones pull crates that need newer Rust.

## Lints

- One list, `rust/Cargo.toml` `[workspace.lints]`, shared with sister projects (Lautta, netvfs, Kirjo), strictest of all; no crate keeps its own. Bare `cargo clippy` fails like CI, but for plain warnings: `-D warnings` on command line only (`make lint`), else a newer compiler's new warning stops every build.
- Off only at function or file that needs it, never crate. Tests may switch off for a whole file: `unwrap_used`, `expect_used`, `panic`, `panic_in_result_fn`, `indexing_slicing`, `arithmetic_side_effects`, `print_*` (inside `#[test]`, `clippy.toml` has some off already). Fake servers (`src/bin`) = tests. Any other rule in a test: at the one function or item. Checked for `tests/`, `src/bin`: `tests/house_rules.rs`. Whole crate or test file: lints qmetaobject's macros break (`piirit-shim/src/lib.rs`, `piirit-app/src/main.rs`).
- Why some: panic silently ends Qt callback or tokio task, release overflow wraps; lock guard held over `if let`/`match` deadlocks Qt callback vs tokio; `.map_err(|_| ...)`, `assert!(r.is_ok())` drop cause, often only clue on phone.
- `significant_drop_tightening`: clippy's own suggestion may split check and update of one lock into two; read it, drop guard by hand.
- stderr: `log_line!`, not `eprintln!` (panics once stderr is closed).
- `Debug` on Qt types names type only (`debug_by_name!`): fields hold what people wrote.
- Own C, C++, `cpp!` blocks: `-Wall -Wextra`, errors when `PIIRIT_WERROR=1` (CI, `make`), not in SDK (older GCC). Phone-only Rust (`cfg(target_arch)`): only RPM build sees it, a plain warning there stops nothing. Bare `cargo` between `make` runs: export it too, else each switch rebuilds shim. `msrv`: `ci/deny-warnings.sh`.
- `unsafe_code` deny, not forbid: no safe binding (qmetaobject wraps none) for `QTranslator` install, voice recording (`QAudioRecorder`), camera's recording sizes (`QVideoEncoderSettingsControl`), QML pictures (`QQuickImageProvider`; also saves notification's round chat picture, and SHA-1 naming platform thumbnails), WebP for Qt (`QImageIOPlugin`), call mic watch (libpulse), speech model download (`QNetworkAccessManager`), web engine's profile and prefs (`SailfishOS::WebEngine::initialize`, `QMozEngineSettings`, opened with `dlopen`: linked, libxul maps at app start), glibc's mmap threshold (`mallopt`, `piirit-app/src/allocator.rs`).
- Hence nine `cpp!` files: `piirit-app/src/translations.rs`, `piirit-shim/src/recorder.rs`, `piirit-shim/src/video_sizes.rs`, `piirit-shim/src/pictures.rs`, `piirit-shim/src/mic_watch.rs`, `piirit-shim/src/notification_hints.rs`, `piirit-shim/src/transcripts/download.rs`, `piirit-shim/src/web_profile.rs`, `piirit-shim/src/webp.rs`; each crate's `build.rs` C++ step exists only for them. Each exception narrowest scope, reason stated, short enough to verify by reading.
- Recorder: host `qtmultimedia5-dev` (`Makefile` lists packages), spec `pkgconfig(Qt5Multimedia)`, links `libQt5Multimedia`. Mic watch: host `libpulse-dev`, spec `pkgconfig(libpulse)`, links `libpulse.so.0`. Both Harbour-allowed. Mic-watch test runs own sound server: needs `pulseaudio`, `pulseaudio-utils`; skipped if absent, except CI fails.
- Model download: Qt's network stack, not a Rust HTTP + TLS one (new, big, TLS certificates its own). Host `qtbase5-dev`, spec `pkgconfig(Qt5Network)`, links `libQt5Network`; Harbour-allowed. Tests point it at loopback host: `PIIRIT_SPEECH_MODEL_URL`, `PIIRIT_SPEECH_MODEL_SHA256`, `PIIRIT_SPEECH_MODEL_BYTES` (all three or none); `PIIRIT_SPEECH_STALL_MS`: silence before a connection is dropped and download goes on from its part (30 s; three in a row bringing nothing = failed). Engine libraries: `PIIRIT_SPEECH_LIBS`, else package's `/usr/share/harbour-piirit/lib/speech/`, else `speech/` beside binary.
- `rust/clippy.toml` bans:
  - `tokio::runtime::Runtime::new`: use `CoreRuntime` (device-only panic)
  - `qmetaobject::single_shot`: tests step via `common::Plan` (see Testing). Sub-second waits work: vendored copy patched (`third_party/qmetaobject.patch`; 0.2.10 zeroed fraction)
  - `std::thread::sleep`: wait on a condition. Poll's gap between looks: `#[allow]` with reason beside

## Testing

Piirit parses almost nothing (protocol, crypto = core's; subprocess ours). Failure mode: misread core JSON or wrong call, unnoticed till phone. Tests aim there.

- `make check`: everything from clean checkout, no phone/account/SDK. Not quite offline: `msrv` fetches 1.75 first time; `integration` fetches pinned `deltachat-rpc-server` first time; `deny` wants advisory DB.
- **Runner `cargo nextest`**, process per test. 100+ test binaries, most start Qt, wait on real timers: `cargo test` ~10 min serialised, mostly idle; nextest runs 32 at once whatever the cores (~485 tests ~2 min on 4 cores, ~1.2 GB), slowest first. Parallel-safe: webxdc, call hosts bind port 0; QML probes copy tree into pid-named dir (`.qml` only, rest linked; removed at test end).

```
cargo install --locked cargo-nextest
```

- Without it `make test` still runs all, slowly (`make check` must work on bare laptop).
- `rust/.config/nextest.toml`: 30 s slow warn, 2 min kill (stuck Qt test named, not job timeout). No retries: second-attempt pass = defect.
- nextest skips doctests: `cargo test --doc` beside it (`Makefile`, `ci.yml`); `ci/packaging-lint.sh` fails tree with one but not other. None today; first would else never run.

1. **Transport unit**: fake stdio server.
2. **Protocol-contract**: recording double journals requests; pins call sequence per onboarding action.
3. **Qt event-loop**: `QT_QPA_PLATFORM=offscreen`.
   - New test: `common::Probe` (`tests/common/probe.rs`) makes temp dir, env, engine, fake core, records steps; test holds probe QML, steps, asserts. Older tests set that up by hand: env first (before engine and server), values steps reach through `common::Handle` (`shared.rs`), which holds the only `unsafe` under `tests/`.
   - Steps scheduled by `common::Plan` (`rust/piirit-shim/tests/common/mod.rs`): each a set wait after one before *ended*; `until` polls a condition. Fixed times from start let an overrunning step pull next one in right behind it, before async answer lands (flaked on loaded runners).
   - `after` also waits till core settled (`piirit_shim::core_settled`: server spawned, no `CoreRuntime::spawn` task unfinished, answer handed to Qt included, no timed call open, 100 ms quiet): late core or slow answer under load delays step, not fails it. Step acting while call held open: `after_busy`. Task living as long as server or sleeping on clock: `spawn_untracked`, or every step waits it out.
   - Fake core holds, not sleeps, when step must act mid-call: `PIIRIT_FAKE_HOLD` (answers), `PIIRIT_FAKE_SLOW_GATE` (relay, backup, transfer), `PIIRIT_FAKE_SEND_GATE` (send's reply), `PIIRIT_FAKE_LATE_ARRIVAL` (message); test removes file once its step ran. Clock knobs (`*_DELAY_MS`) only for races played out inside one step or inside fake core: app's own round trip (event to Qt, next ask) takes what it takes.
   - `until` waits on everything step reads, not just first sign: page up ≠ caller's name in, row there ≠ row filled. Probe stepping itself in QML: end waited on, not fixed backstop.
   - Audit: `PIIRIT_FAKE_ANSWER_DELAY_MS=400` makes every answer late; suite must pass. Known exception: `io_pause_core_away` (fake server lives 300 ms by design).
   - Event orders (`tests/event_orders.rs`): seeded random core events and reader moves; fake core plays them from `PIIRIT_FAKE_SCRIPT` file in real core's event order. After each step: live list and chat equal fresh load, notifications match rows. Failure prints seed and trace; replay or widen: `PIIRIT_EVENT_ORDER_SEED=N PIIRIT_EVENT_ORDER_STEPS=M cargo nextest run --run-ignored only -E 'test(the_order_asked_for)'`.
   - Absence checks ("nothing reported") wait on what must have happened first (e.g. `MicWatcher::attempts`), never a sleep: starved runner sleeps through it and passes.
   - Bare `single_shot` denied in tests (clippy ban below, no file-wide allow); only `Plan`, one in-step wait (`calls_ring_setting.rs`) and `single_shot.rs` (tests vendored patch) allow it.
4. **QML load**: stub Silica (`tests/silica-stubs/`), real pages, driven by `objectName`. Stubs have no layout: nothing proves page *looks* right.
   - Silica `EnterKey` attached prop unstubbable (QML forbids capitalised property names; `qmetaobject` can't register attached types): pages using it can't load. Put shown content in loadable component.
   - Lay that out with bindings, not `Column`: positioner sizes in polish pass, never runs windowless; geometry reads zero.
5. **Static QML** (`tests/qml_syntax.rs`): Qt 5.6 rules Qt 5.15 accepts silently, plus tree rules: every peer-chosen string drawn as plain text (Silica headers can't, hence `ConversationHeader`); file URLs encoded per segment; only picker pages import `Sailfish.Pickers`; every delegate `model.<role>` exists in its model; repeating `Timer`, endless animation has a `running` condition or stops itself; no `console.*`, `print()`; time of day only through Silica's `Format` (phone's 12/24-hour setting).
6. **Real-core integration** (`real_server`, `real_core`): gated on `DELTACHAT_RPC_SERVER`, offline. `make test` skips them; `make integration` (in `check`, CI `integration`) sets it. `real_core.rs` tells undecodable request from undeliverable.
7. **Packaging** (`ci/packaging-lint.sh`): spec parses, desktop entry validates, shell scripts clean, catalogs current, `lrelease`-clean, every `docs/*.md` a comment names exists. Missing tool = SKIP locally; CI `PACKAGING_LINT_STRICT=1` fails (as `HARBOUR_CHECK_STRICT=1`).
8. **Report-script** (`ci/sonar-report-selftest.sh`): only script talking outside GitHub; run vs stub of SonarQube's four endpoints (no analysis at test time; CI can't reach `sonarcloud.io`, why script exists). Missing python3, jq or curl = SKIP locally, FAIL in CI.
9. **Runner-setup** (`ci/apt-install-selftest.sh`): apt-source keep rule proved on test's own dir. Inverted = deletes install archive, fails everything. Mirror pick and fallback proved against stand-in apt (down, trickling) and curl (mirrors of set speed).
10. **Change-filter** (`ci/changes-selftest.sh`): which PR skips Rust jobs. Most cases guard costly side: code read as docs = green without tests.
11. **Crash stacks** (`ci/core-backtraces-selftest.sh`): real core (gdb-written) named as CI names one, read back to a stack. Missing gdb = SKIP locally, FAIL in CI.
12. **Changelog entries** (`ci/changelog-selftest.sh`): `scripts/changelog-draft.sh` groups, orders, refuses bad files; repo's own `changelog.d/` valid; no `## Unreleased` back in `CHANGELOG.md`. Wrong = entry missing from release notes.
13. **Random text into parsers** (`rust/piirit-shim/src/parser_checks.rs`): message Markdown, link cleaner, mail HTML, connectivity report cut peer's or core's text by byte offset; wrong offset = panic = Qt callback or tokio task gone, no trace. Checks for any input: only our tags and escaped text reach `StyledText`, nothing shown that was not written, cleaning a link only removes parameters, report rows and quota bar agree. Models: samples built by the rules, expected result exact (Markdown to tags, link without trackers, mail's words line by line, long message back as typed, report relay by relay).
    - `proptest` in `test`: pieces of each parser's vocabulary, odd characters, model samples cut or shuffled at any character. 256 cases a property, fixed seed: same cases every run, red comes from the change. Not checked: what `StyledText` draws of the tags, anything outside the models (unit tests beside each parser).
    - Weekly (`ci/fuzz.sh`, `make fuzz`, `scheduled.yml`): new input. Same proptest, fresh seed, a million cases; then libFuzzer, same checks, inputs grown by coverage from `rust/fuzz/seeds/`, 5 min a target. Red = real bug, blocks nothing: add printed or saved input as unit test beside parser, fix.
    - `rust/fuzz` = own workspace (nightly, own lockfile, not shipped), compiles the four parsers, `entities.rs` and the checks by path, no Qt: those six files use nothing else of the shim, no crate. `make fuzz-check` (in `check`, CI `test`) compiles it.
14. **PR rules** (`ci/pr-rules-selftest.sh`): `ci/pr-rules.sh` (`pr.yml`) fails a PR whose title isn't `type(scope): outcome`, a `feat`/`fix`/`perf` changing what the RPM ships (`qml/`, a crate's `src/`, `csrc/`, `translations/`, `icons/`, desktop entry) without adding `changelog.d/<PR number>.md`, a `CHANGELOG.md` edit outside `chore(release)`, in a PR from this repo's own branches, a commit whose author or committer address isn't a noreply one (`noreply@anthropic.com`, GitHub's): git with no identity set publishes login and host name.
15. **House rules** (`tests/house_rules.rs`): every dependency `cargo metadata` names (dev, build too) has a row in "Dependencies" table below (hence `docs/BUILDING.md` runs Rust jobs: `ci/changes.sh`); no plain comment past four lines in shipped Rust (tests, QML, scripts hold older ones: trimmed when touched); `// SAFETY:` note above every `cpp!` block; test files switch off whole-file only what "Lints" above allows.
16. **Downloads** (`ci/downloads-selftest.sh`): every curl fetch, SDK image pull, `fetch-emoji.py` tries again after a dropped connection (#531), against stand-ins.

Aspiration, tracked not gated: test volume > source volume.

## Static analysis

SonarQube Cloud reads every PR but docs-only (`.github/workflows/build.yml`, `sonar-project.properties`). **Report, not gate**: `ci.yml` decides. Separate workflow: green `make check` on laptop = green CI, no hosted service.

CodeQL: advanced setup (`.github/workflows/codeql.yml`), default setup off (GitHub refuses both). Languages, suite, categories as default setup; Rust swaps one query for ours (HARBOUR.md). Code-scanning ruleset blocks merge on any alert.

- Coverage **imported**: `make sonar-reports` writes `rust/target/sonar/lcov.info` (`cargo llvm-cov`, whole workspace), run before scan; without, confident 0.0%. Needs `cargo-llvm-cov`: opt-in, not in `make check`. Uses nextest if installed, profile `ci` as CI's `test` (else llvm-cov's `cargo test`, ~10 min instrumented).

```
rustup component add llvm-tools-preview
cargo install --locked cargo-llvm-cov cargo-nextest
make sonar-reports
```

- Clippy **not** handed over; Sonar's pass off (`sonar.rust.clippy.enabled=false`): Sonar runs cargo at root, workspace under `rust/` (other clippy or none); report would be empty (`make lint` denies warnings; rest in excluded `third_party/qmetaobject`) yet cost `cargo clean` + full rebuild.
- `sonar.tests`: fixtures apart, so coverage, duplication measure shipped code (fixtures would dominate).
- `sonar.exclusions`: vendored crates, patched qmetaobject, rendered icons, `translations/` (39 `.ts` catalogs read as TypeScript).
- `sonar.coverage.exclusions`: `qml/` (no report possible; one QML JS line = 0% new-code coverage, fails gate).
- `sonar.issue.ignore.multicriteria`: decided-against findings, one rule per path, reason beside: qmetaobject glob import, cognitive complexity in tests/fake servers, char-class name as repeated literal.
- Scanner uploads, exits; server processes later. `scripts/sonar-report.sh` asks server from same runner, prints quality gate, measures, open issues to log + step summary. Step `continue-on-error`: outage = warning.

## CI

`ci.yml` = gate, runs what `make check` runs.

- **Packages via `ci/apt-install.sh`**, not bare `apt-get`: `apt-get update` fails if *any* repo fails; image ships unused ones. Script drops third-party lists, keeps Ubuntu's wherever they are (list kept only if it names `ubuntu.com` host), so archive it installs from survives.
- **Mirror timed per job**: runner's `azure.archive.ubuntu.com` trickles debs on some runners (seen 26 kB/s, 1 h; neighbours in same run 16 s), indexes fast even then. apt moves to next mirror only on error, never on slow. So after index, script reads 2 MiB of biggest deb from each mirror in `/etc/apt/apt-mirrors.txt` plus `mirrors.edge.kernel.org` (≤5 s each), writes list fastest first; `security.ubuntu.com` stays last. Log line per mirror: `apt-install: <url> <n> kB/s`.
- Runner's mirror (`azure.archive.ubuntu.com`) slow or down: apt retries each file 3 times, drops one stalled 30 s; update or install still failing = next mirror in list first (older image's lists: `archive.ubuntu.com`), tried once more. Next mirror may be silent too (seen: azure and `archive.ubuntu.com` both, apt looping on index 10 min): fallback asks each other mirror, `mirrors.edge.kernel.org` too, for release's `InRelease` (≤10 s; curl's error line in log); those answering go first, failed one last. Second try's update and download capped (`APT_LAST_TRY_SECONDS`, 600): job fails, never hangs. Selftest drives a stand-in apt that fails or hangs.
- **Docs-only PR skips Rust jobs** (`test`, `msrv`, `integration`, `harbour`): `changes` job runs `ci/changes.sh` on merge commit's diff vs base. Only `*.md` outside `vendor/`, `third_party/`, not this file (tests read those). Skipped job passes required check. Push to `main`, dispatch: everything. Sonar (`build.yml`) skipped too: own `changes` job, same script; markdown's only Sonar finding would be a secret, GitHub's secret scanning reads it anyway. `packaging`, `deny`, `zizmor` always (seconds each).
- **Rust jobs cache `target/`** (`Swatinem/rust-cache`, `rust` workspace). `msrv` own key (builds `+1.75.0`; action keys on default toolchain; shared slot = both miss). `CARGO_INCREMENTAL: 0`: incremental state never reused.
- Cache helps less than it looks: warm clippy ~20 s; `test` cost = suite waiting on timers, not compile.
- **Test job installs `cargo-nextest`**, `ci` profile: `fail-fast` off (report all), failures inline and repeated at end (summary is what's read in 200-line log).
- **Test killed by a signal leaves its core** (#239): test job points `kernel.core_pattern` at `$RUNNER_TEMP/cores`, proves a core lands, then on failure `ci/core-backtraces.sh` prints every thread's stack and keeps core, binary, stacks as `test-cores` artifact (7 days). Rare crash, no local repro: next one comes with its stack.

## Translations

- Strings = `qsTr()` in `qml/`. `translations/piirit.ts` = untranslated source; `translations/piirit-<lang>.ts` per language Sailfish ships.
- `scripts/update-translations.sh`: one `lupdate` regenerates all; new string `unfinished` everywhere. `ci/packaging-lint.sh` fails on drift from that run; `tests/translation_catalogs.rs` on any untranslated string.
- App loads `piirit-<lang>.qm` from `scripts/release-translations.sh` (`lrelease`): RPM `%build`; locally `make translations` (beside `.ts`, where source-tree run finds them). Tools: Debian `qttools5-dev-tools`, SDK `qt5-qttools-linguist`; also test dep (test compiles German catalog).
- `<lang>` matched by `QTranslator` vs locale, most specific first: `de` all German; `pt_BR` Brazil only; none = English catalog (plural forms).
- New language: three-line header (in `update-translations.sh`) to `translations/piirit-<lang>.ts`, run script; `lupdate` fills plural forms.

## Dependencies

Few, each justified; `cargo tree` = list, table = why, so drop proposal starts from cost.

| Crate | Use | Why it stays |
|---|---|---|
| `tokio` | server subprocess, pipes, event loop | async transport; `process` reaps child |
| `serde`, `serde_json` | wire JSON | core contract = JSON-RPC |
| `qmetaobject` (vendored), `qttypes`, `cpp`, `cpp_build` | Qt from Rust | whole UI; `default-features = false` drops `log` bridge |
| `jiff` 0.2 (+ `jiff-core`) | viewer timezone, day headings, capture names | not in `std`; `localtime_r` needs denied `unsafe`; `chrono` unmaintained (RUSTSEC-2026-0543), `time` past 1.75 and no local offset with threads; 1.0 needs Rust 1.85 |
| `qrcode` | invite as code | one crate, no deps |
| `rqrr` (+ `g2p`, `lru`) | code from camera | QR decoder too big to vendor |
| `mp3lame-encoder` (+ `mp3lame-sys`, `autotools`) | voice message MP3 (`voice.rs`) | phone recorder has no encoder iOS plays as voice; LAME = desktop client's; pure-Rust ones need Rust > 1.75 or are shine ports (no psychoacoustic model) |
| whisper.cpp (submodule, not crate; ggml inside) | voice message to text (`piirit-speech`) | runs Whisper on phone CPU (ARM NEON, dotprod), quantised models, no runtime deps; MIT |
| Silero VAD v5.1.2 (ggml model file, `vendor/silero-vad`) | "No speech" check before transcribing, where to cut long messages | whisper.cpp runs it, nothing new linked; tells short speech from beeps, whisper's own score can't; MIT |
| `rusqlite` 0.31 (+ `libsqlite3-sys`, `hashlink`, `hashbrown` 0.14, `ahash`, `zerocopy`, `fallible-*`, `smallvec`, `bitflags`; build: `pkg-config`, `vcpkg`, `version_check`) | voice transcripts (`transcripts/store.rs`), sounds' waveforms and heard marks (`sounds/store.rs`), full-text index for search later | standard SQLite binding; links phone's `libsqlite3.so.0` (Harbour-allowed), no bundled copy; 0.32+ use `c"…"` literals (Rust 1.77) |
| `miniz_oxide` 0.8 (+ `adler2`) | office file's stored page picture, webxdc app's icon and name out of the zip (`page_preview.rs`) | inflate only, pure Rust, what `flate2` and std's backtrace use; zip directory read by hand: `zip` 2.x pulls a dozen crates, some past 1.75 |
| `cc` (build) | compiles whisper.cpp, ggml, C glue from `build.rs` (`piirit-speech`, `piirit-video`); finds target compiler for FFmpeg, x264 `configure` | rust-lang's own; knows cargo's target, sb2 compiler; else hand-built compiler calls |
| `hmac` 0.12, `sha1` 0.10, `md-5` 0.10 (+ `digest`, `crypto-common`, `block-buffer`, `generic-array`, `subtle`, `typenum`, `cpufeatures`) | signatures of ICE and TURN messages (`piirit-ice`) | what both protocols ask for (RFC 8489); RustCrypto, used all over; `webrtc` crates bring dozens more, need newer Rust |
| `proptest` 1.8 (+ `rand` 0.9, `rand_chacha`, `rand_core`, `rand_xorshift`, `ppv-lite86`, `getrandom` 0.3, `num-traits`, `autocfg`, `unarray`; lock only, other targets: `r-efi`, `wasi`, `wit-bindgen-rt`), tests only | random text into message parsers (`parser_checks.rs`) | standard Rust property testing, shrinks failing input to smallest; `std` feature only (no fork, timeout: nextest does both); 1.9+ needs Rust 1.82; `getrandom` held at 0.3.3 in lock (0.3.4 brings edition-2024 `wit-bindgen`: vendored build fails to parse at cargo 1.75); `quickcheck` shrinks strings worse, no string-from-pattern |

- `mp3lame-sys` carries LAME 3.100 C source, builds via its `configure` + `make` (C++ build host has both). Only non-Qt C dep; `rust/deny.toml` allows LGPL-3.0 for its two crates only (LGPL code conveyable in GPLv3 work).

### Calls and a change of network

- Gecko binds call to address phone had at start, never gathers again: on another network call is over 30 s later. So app does ICE, STUN, TURN with other end (`rust/piirit-ice`); Gecko does small ICE with app on loopback (`call_link.rs`, `calls.js`). DTLS, SRTP pass through unread: still end to end.
- One UDP socket a family for whole call, unbound: kernel picks address. Own address looked up twice a second (route lookup, nothing sent). Another one: relay servers and ways asked anew; old way stays until another is proven.
- Description names phone's other private IPv4 addresses too (hotspot, USB, VPN; `/proc/net/fib_trie`), as engine did; no public one beside a VPN. Change of those alone is no move.
- Queue full ahead of weak link (answers 0.3 s late, or none for 4 s while packets still come): page is told (`link-slow`), sends small voice. Engine sees only loopback, its own ICE no longer notices.
- Way is taken only if they signed from there and answered our own signed check in last 5 s; kept while they are heard over it. No answer and no packet over it for 30 s: call over, nothing more sent. RFC 7675 wants answers for that; packets count too, our choice: full queue eats answers while sound arrives. While they are heard, other ways are asked seldom: checks would fill link further.
- Engine's sound is held till other end is known to read it (its sound or data channel came; 5 s at most): on 30 kbit/s it filled the queue, our last DTLS flight was lost there again and again, call connected after 16 s or never. Costs about one round trip of first sound at most, usually none: they can't read it sooner.
- Needs pref `media.peerconnection.ice.loopback` before engine's first call (`web_profile.rs`), and microphone: without it Gecko hides loopback, connects by itself. Engine shows no loopback although it should: later calls are its own until app restarts. That one: placed, it goes out without relays; answered, it ends as failed. Engine without `setConfiguration` asks for servers before microphone is known: `/ice-early`, real ones.
- Relay server on IPv6 asked for IPv6 address (RFC 6156): unless told server takes IPv4 to be meant, chatmail-turn refuses that there.
- Other end on Piirit ≤ 2.7.0 never follows: its Gecko takes no packets from new address.
- dconf `/apps/harbour-piirit/call_link` false: engine connects, as before.
- Tests: `world.rs`, two ends, routers, relay server, loss, moves, no clock. Real engines: lab bench, phone.

### Making a video smaller

- Picked video recoded before send when ≥ 4/5 of core's recommended message size or outgoing media quality set worse (`rust/piirit-shim/src/video.rs`, `plan` in `rust/piirit-video`, #111). Phone recorder writes several times that; core sends as-is. Nothing Harbour lets app link recodes (GStreamer, codec libs off list), so `rust/piirit-video` builds codecs in, as `mp3lame-sys` LAME.
- **FFmpeg 7.1** (LGPL-2.1-or-later), `third_party/ffmpeg`, `release/7.1`. `--disable-everything` plus: `mov` demuxer; H.264, HEVC, AAC decoders + parsers; AAC encoder; `mp4` muxer; swscale; swresample. For voice to text (`piirit-speech`), waveform and length of every sound shown (`piirit-shim/src/sounds/shape.rs`): `mp3`, `aac` (ADTS), `ogg`, `wav` demuxers; MP3, Opus, Vorbis, 16-bit PCM decoders; their parsers. WebP decoder (brings VP8, EXIF reader; EXIF never handed over): Sailfish has no Qt plugin for it, app gives its own (`piirit-shim/src/webp.rs`), still pictures only. No network, devices, filters, autodetected libs: picked-file attack surface = few demuxers/decoders.
- **x264** (GPL-2.0-or-later), `third_party/x264`, `stable`, 8-bit 4:2:0 only. FFmpeg's own H.264 encoders wrap external libs; openh264 lacks B-frames, looked worse at same rate.
- Both GPL-3.0-or-later compatible, built from source into one executable (not bundled binary like core). `build.rs` runs each `configure` with cargo's target compiler (under scratchbox2 = target's own: native, like LAME). ARM asm on; x86 off (needs nasm; x86 only test host).
- Same x264 linked again into call H.264 encoder: Gecko encodes H.264 only via on-disk media plugin (`HARBOUR.md`).
  - `build.rs` builds `csrc/gmp_h264.cpp` → `libpiirit.so`, target C++ compiler, vs Gecko plugin headers `third_party/gmp-api` (BSD, Apache-2.0; `SOURCE.md` there).
  - Laid out as Gecko looks: `gmp-piirit/1.0/libpiirit.so` beside `piirit.info`, in `OUT_DIR` and beside binary (spec installs from there).
  - Only three entry points exported; x264 hidden. `gmp-check` (`tests/gmp_check.cpp`) = Gecko stand-in, run by `tests/gmp_h264.rs`.
- Cost: binary few MB heavier; plugin ≈ x264; clean build ~1 min native at 4 jobs, ~8-12 min in SDK at one.
- Kept across builds when unchanged (`rust/piirit-video/build_reuse.rs`). Cargo reruns `build.rs` on any newer mtime under `third_party/`, and fresh checkout (every CI run) makes all new: configure + make from zero, cached libs unused. Stamp beside each install instead: submodule commit, configure and make command, configure's env, compiler `--version`. Same = kept. No commit readable (tarball) = built every time. Edit inside submodule without commit unseen: `cargo clean -p piirit-video`. C glue `rust/piirit-video/csrc`, small; Rust tests (`rust/piirit-video/tests`) vs clips made by same libs, no binary fixtures. Dependabot moves FFmpeg along its branch; x264 by hand (Dependabot can't reach code.videolan.org).
- `tokio` `net`: webxdc host loopback socket; adds only `socket2` (tokio's socket platform layer). Alternative was zip reader + inflate for archive core already reads. Call host (`call_host.rs`) same socket, adds nothing: calls-webapp committed as one released file, compiled in (`vendor/calls-webapp/`); no node toolchain. Map app same way: Desktop's `maps.xdc` (`vendor/maps/`), compiled in, handed to core; its tiles fetched by core through webxdc host.

### Turning voice into text

- Voice messages transcribed on phone, experimental switch (#133): `rust/piirit-speech`. Sound never leaves phone. Model (`ggml-small-q5_1.bin`) downloaded when switched on, not packaged.
- **whisper.cpp 1.9.6** (MIT, ggml inside), `third_party/whisper.cpp`, tag `v1.9.6` commit. CPU only: Harbour allows no GPU/NPU path. Moved by hand, not Dependabot (no fix-only branch): measure accuracy, speed on phone first.
- `build.rs` compiles whisper.cpp + ggml with cargo's target compiler (`cc` crate), no CMake: its configure probes host, fetches KleidiAI. Defines mirror whisper.cpp CMake defaults minus OpenMP (libgomp not Harbour-allowed; ggml's pthread pool instead), BLAS, GPU backends. `-O3`.
- Shared lib, `dlopen()`ed: aarch64 phones differ, binary must run on all. `libpiirit-speech-v82.so` (`armv8.2-a+dotprod+fp16`: Jolla Phone 2026), `libpiirit-speech-v8.so` (`armv8-a`: Xperia 10 II, OnePlus 6: Snapdragon 845 lacks dotprod, SIGILL); `is_aarch64_feature_detected!` picks. x86_64 (tests only): one `libpiirit-speech.so`, `x86-64-v3` (AVX2: GitHub runners have it; SSE2 only: ~1 min per engine test).
- Exports three functions (`csrc/speech.h`, version script); whisper.cpp, ggml hidden (`--exclude-libs,ALL`); `-z defs`, links libc, libm, libstdc++, libgcc_s, ld-linux only. Phone: `/usr/share/harbour-piirit/lib/speech/` (`HARBOUR.md`). Dev: `rust/target/<profile>/speech/`; tests: `PIIRIT_SPEECH_LIBS`.
- Run on own thread, never caller's: pinned to given cores, nice 19 for background jobs (unprivileged thread can't raise nice back). ggml's worker threads inherit both.
- Sound: piirit-video's FFmpeg (above) → 16 kHz mono float, capped.
- Decoding: greedy, phrase timestamps, flash attention, whisper.cpp's temperature fallback kept. `audio_ctx` trimmed to window plus ~2.5 s, in 256s. 256s because flash attention padded to 256 without mask until whisper.cpp 1.9.6: padding held an earlier encode's leftovers, same clip gave other text (FLEURS English, 100 clips, 1.9.5: WER 6.9 % in 256s, 7.0-7.8 % in 64s). Finer steps not measured since.
- Silence first: Silero VAD (`vendor/silero-vad`, 0.9 MB, beside libs) over whole clip, one thread (30 s: 0.3 s on x86). No 32 ms frame over 0.3 = "No speech", nothing decoded. Measured with shipped model, Opus: 24 noises (silence, white, pink, brown, hum, 50 Hz-1 kHz tones) at most 0.19; 100 FLEURS English clips (1.2 s, 2 s, 3 s cuts, whole) at least 0.38. Whisper's no-speech token can't: > 0.6 called 23/40 1.2 s and 8/40 3 s cuts silent; 440 Hz tone 0.44, decoded "I". whisper.cpp alone turns silence, hiss into "Thank you.".
- Windows (`src/windows.rs`): clip over 30 s cut by same Silero frames, each window its own `whisper_full` run over its own samples (`offset_ms` would not do: encoder reads on past window's end, words come twice). Window starts at speech, ends at last pause (0.3 s) that fits 30 s and reaches into its last 15 s; no such pause: quietest frame of last 5 s. Clip up to 30 s: one window, whole. Frames over 0.1 always decoded, 1 s kept either side; rest left out, but first heard again alone (over 1 s): detector remembers, after loud speech it misses quieter speech (11 s, 30 dB down, 24 s later: gone; alone: 0.8 and up). Measured, `jfk.wav`: 48 noises after it (white, brown, pink, bursts, clicks, 50 Hz-1 kHz tones, -60 to -10 dBFS) at most 0.05 from 0.5 s on; clips quiet throughout, 10-40 dB down in white, pink noise (72 mixes of 45 s, before second hearing): 1 loses 0.6 s, 2 count as no speech, all three with noise as loud as speech; over 0.2 instead: 9 lose words. Accuracy at cuts, real model: not measured.
- Word times (`src/words.rs`), for lighting words as they are said: whisper times phrases, words are spread over phrase's voiced 20 ms steps by length; Chinese by character. Kept with transcript (`words` column, schema 2). Measured, shipped model, 15 clips of TIMIT sentences (18-58 s, hand-marked words): start off by 100 ms (median), 93 % within 0.3 s. Whisper's own token times: 71 %; its DTW: 97 %, but experimental, no flash attention, one more decode. With timestamps whisper.cpp decodes on from last phrase to window's end: for silence there it says "Thank you." (1 of 40 FLEURS English clips), so glue ends window unless 0.2 s of speech (Silero) is left. Word times on against off, 40 FLEURS clips each: English 7.2 against 6.4 % words wrong, German 11.5 against 10.8, Mandarin 23.1 against 25.7 (characters); TIMIT 4.2 against 4.0; same speed within 5 % (x86).
- Whisper kept going (`before_token`, `windows::hold`, #622): with timestamps it may end message after a short first sentence, or put that sentence's end at window's end; whisper.cpp then skips rest of window. Message ending with 1 s of speech (Silero) left: phrase's end is written twice, so whisper.cpp starts a new pass there; text so far stays as it is. Phrase ending with more speech in it than its letters can be: goes on. After music, a crowd whisper is right to end, makes text up in new pass: one try only, kept if sure (mean log probability over -0.4) and no repeat. Measured there, shipped model, x86: 6 cut clips -0.20 to -0.13, all whole; music, crowd, reversed speech, other language -0.50 and less, or repeats: 10 of 10 left out. Mumbled speech, loud noise can be under -0.4 too: stays cut. Another voice after message (TV) is written down. 9 cut Piper clips (greeting, pause, quieter rest): 5 whole, 4 only one sentence more (80-letter phrase given 12 s of speech, 4 frames per letter; limit can't be that strict: slow German speaker needs 6).
- Each window starts without text of one before (whisper.cpp prompts with it within one call): windows end at pauses, and text of a looping window would prime next one; whisper.cpp itself drops it for last 5 s, as it makes decoder repeat. Longer `audio_ctx` after shorter: new whisper state; before whisper.cpp 1.9.6 longer one read shorter one's leftovers.
- Language: one detection step, every run (one language given too), on window with most speech, trimmed to `audio_ctx` like decoding. Only whisper.cpp API that sets state's `audio_ctx` is `whisper_full`: glue runs it with encoder refused, then detects. FLEURS, 9 languages, 865 clips: whole sentences same pick as full 30 s window, half the time; 1.2 s, 2 s cuts 5x faster, up to 4 % more wrong picks.
- Selectable languages (`qml/js/Speech.js`): FLEURS test WER ≤ 25 % (Mandarin: CER) with shipped model, decoded as app does, 25 clips each, OpenAI normalizers, before word times: 13 of 38 (#286 has table); over 15 % noted in list (7). Rest greyed; Cantonese also because `small` has no `yue` token, Tatar has no FLEURS set.
- Kept across builds like FFmpeg (`build_reuse.rs` stamp, per CPU level); glue built every time. Clean build: whisper.cpp ~1 min native at 4 jobs per lib (aarch64: two). Lib x86_64 ~2.3 MB stripped.
- Tests (`rust/piirit-speech/tests`): engine against whisper.cpp's weightless `models/for-tests-ggml-tiny.bin` (plumbing, never text), one at a time (nextest group `speech-engine`: ggml threads spin, starve each other); Silero model real there too (silence, noise, tones stop before decoding; 1 s, 2 s speech gets past; silence after speech not decoded, quiet speech after loud is). What whisper decides: same file with small weights that say a script, whatever sound (`scripted_model`). `PIIRIT_SPEECH_MODEL=<ggml model>` adds real-model tests: `samples/jfk.wav` whole, 2 s, 1 s cut, twice with silence between and after, silence, hiss, tone. Decode: WAV and Ogg Opus written by test, AAC by same FFmpeg, MP3 = whisper.cpp's sample; no Vorbis (no encoder built).

## Comments

Comments, docs: caveman-full.

- Default: no comment. One only for constraint, external quirk, invariant code can't show; one line where possible, four max.
- Don't restate names or signatures, narrate steps, explain fix just made: PR carries that.
- Terse fragments. What is true now, why; keep constraints.
- No changelog, bug report, history, story (git's job). Delete comment rather than turn it into history.
- Identifiers, paths, flags exact. Item doc comments stay (`missing_docs` denied).

## Packaging: the supported path

`.github/workflows/rpm.yml` builds device RPM unattended on `ubuntu-latest`, `docker run` of Sailfish SDK, via `scripts/build-in-container.sh` (anyone with Podman or Docker same way). Reproducible: a release rebuilds byte for byte, checked before publishing (`docs/VERIFYING.md`). Dispatch from Actions tab (inputs: SDK version, release) or push `v*` tag. Push to `main` builds too: RPM per `main` commit, and `main`'s cache (where every new branch starts) stays current. **aarch64** only: only arch targeted or built.

```sh
./scripts/fetch-rpc-server.sh                        # bundled server binaries
mb2 -t SailfishOS-<ver>-<arch> -X build-init
mb2 -t SailfishOS-<ver>-<arch> -X build --no-check
```

- `-X` (`--no-fix-version`): spec `Version:`, not git tags. Needed **on `build-init`** too: else it stops at version-fixing, never writes `.mb2/spec`; `build` fails identically.
- `build-init` first (`build` reads `.mb2/spec` within 1 s).
- `--no-check`: tests host-oriented; spec has no `%check`.

Env requirements:

- **Tree in SDK user's home** (`/home/mersdk/<name>`), not `/build`/`/share`: sb2 redirects unknown absolute paths into target rootfs, so `mb2` writes `.mb2/spec` outside, rpm reads inside (file exists, can't open). Dir = package name (`mb2` derives it).
- **i686 rustlib at SDK's `/usr/lib/rustlib`.** `mb2` installs rust into *target*; build-script links run sb2 host mode (`/usr` = SDK). Copy from tooling. `ci/build-sdk-image.sh` bakes it in; upstream image needs it per build.
- **Not root.** `sdk-manage` refuses ("Cannot determine Mer SDK user"), target snapshot never initialises. Chown checkout to image's `mersdk` uid (read, don't assume), hand back for artifact upload. Script does both as root in container; host needs no sudo.

`scripts/build-rpm.sh` wraps dev path, `sfdk build`.

## Cutting a release

Release = `rpm.yml` run for a version, on `main`:

1. Bump `rpm/harbour-piirit.spec` `Version:` + every workspace crate's `Cargo.toml` (`ci/packaging-lint.sh` fails on drift); refresh `Cargo.lock` (`cargo check`); write version's `CHANGELOG.md` section from `scripts/changelog-draft.sh` output (condense), remove `changelog.d/` files in same commit. After last `main` merge into release PR, redo for entries it brought. Merge. Release run fails while `changelog.d/` has entries.
2. Dispatch `rpm.yml` on `main`, version in `release` input (tags `v<version>` itself); or push `v<version>` tag on merge commit.

Builds with spec's `Release: 1`, not run-number stamp. Refuses version ≠ spec, dispatch off `main`, `sfos_version` ≠ `build-in-container.sh` default (rebuild's SDK). Second runner rebuilds same commit meanwhile, as `docs/VERIFYING.md` tells users (`verify-release.sh`, Podman, other TZ, umask); `compare` job: not byte-identical = no release.

Rehearsal: dispatch with `rehearse` ticked, any branch. Same cold build, rebuild, compare; tags and publishes nothing; together with a version, or on a `v*` tag, refused. Use when release path changed. Publishes GitHub release `v<version>`: device RPM, `SHA256SUMS`, `CHANGELOG.md` section as text (`scripts/release-notes.sh`; missing fails run). Debug/source RPMs stay run artifacts.

Harbour intake by hand: upload release RPM; `docs/HARBOUR.md` = what validator will say.

## What a device build costs

Measured 2026-10-26, `ubuntu-latest`, one cargo job (runs 309-326):

| Step | Warm (cache, libs kept) | Cold (release, or C libs changed) |
|---|---|---|
| Pull the SDK image | ~90 s | ~90 s |
| FFmpeg + x264 | 3 s | 3-7 min (four make jobs) |
| Rest of build (deps, app, LTO link) | ~2.5 min | ~5 min |
| Validate against Harbour | ~30 s | ~30 s |
| **The whole run** | **~6 min** | **~16 min** |

Release: build and rebuild side by side, then `compare`: ~17 min, longer when runners queue. Runner speed varies by up to 1.5x between runs.

`rpm.yml` runs one job: at 2 or 4 cargo stalls in sb2 often enough to cost more than it saves (Spec constraints).

Payoffs, in order:

- **Derived SDK image.** `ci/build-sdk-image.sh`: `coderus/sailfishos-platform-sdk` by digest → one arch not three, `BuildRequires` preinstalled, i686 rustlib at `/usr/lib/rustlib`; flattened (deleted files in layers still weigh), then cut into six layers (`ci/split-layers.py`): one 2 GB layer came down from ghcr as one stream, 0:29 to 3:49; six pull in parallel, 10–19 s. 5.04 GB pull → ~2.3 GB; `zypper` off critical path.
- **FFmpeg/x264 kept when unchanged** (Making a video smaller): most of a build was them, rebuilt every run.
- `rust/target`, crates carried between runs. Key: image, `Cargo.lock`, C lib sources and recipe; exact hit never re-saves, so key moves when there's something new to save.

## What a package weighs

aarch64, SDK 5.2.0.15, 1.0.0 (`rpm/harbour-piirit.spec` 1.0.0-1, run 152). "In the package" = zstd payload (download); raw = on phone:

| raw | in the package | what |
|---|---|---|
| 20.42 MB | 9.38 MB | `libexec/deltachat-rpc-server` |
| 5.83 MB | 1.46 MB | `%{_bindir}/%{name}` |
| 3.05 MB | 3.01 MB | `qml/art/intro-*.png` |
| 1.42 MB | ~0.1 MB | 41 `.qm` catalogs |
| ~0.7 MB | ~0.6 MB | rest of `qml/`, icons, `LICENSE`, `SOURCE.md` |

- Server = fixed: upstream stripped static-musl build, nowhere else for it (`HARBOUR.md`). Rest ours; two fixed:
- **Pictures at draw size.** `IntroPage` draws at `min(width * 0.42, height * 0.30)`: 453 px tallest phone, 614 px Jolla Tablet. 1254 px PNG masters (already compressed) shipped whole, scaled down on device. Five at 640 px = 0.75 MB, not 3.05 MB. `the_intro_pictures_are_the_shape_the_shader_reads` pins both ends of range.
- **Stripped by `[profile.release]`, not rpmbuild** (doesn't strip here): validator said `file is not stripped!` up to 1.0.0, 2.08 MB symbol tables. `strip = "symbols"` removes them; `main` stays reachable via `.dynsym` (`HARBOUR.md`). Same block: `lto = "thin"`, `codegen-units = 1`.

Those three settings, `main` vs branch:

| | before (run 160) | after (run 161) |
|---|---|---|
| Download | 15,027,710 B (14.33 MiB) | 12,254,749 B (11.69 MiB) |
| Installed | 65126 blocks (31.80 MiB) | 55270 blocks (26.99 MiB) |

LTO: build 5.5 → 6.5 min at one cargo job.

## Spec constraints

In `rpm/harbour-piirit.spec`:

- **Cargo jobs under sb2 = define, 1.** At `-j2`/`-j4` cargo stalls in sb2 (futex-waiting forever on unreaped child during qmetaobject C++ glue), so `%{jobs}` defaults **1**; `rpm.yml` always passes `mb2 build --define "jobs 1"`. sb2 only; native OBS worker lets cargo pick. Build temporaries kept in build dir: parallel link via shared `/tmp` under sb2 can lose fresh object file. `--define "jobs N"` for local trial.
- **No fork in a threaded program under sb2.** `libsb2.so` wraps `close` (`open`, `dup` too) with a lock; child forked while another thread holds it waits forever at its first `close`, parent with it, no error. std's `posix_spawn` is safe; std forks instead when command sets or clears `PATH` and names a bare program. `cc` ≥ 1.6's `Tool::to_command` copies whole environment in, `PATH` too: whisper.cpp's 4 compile threads hang about 1 build in 10. Hence `command` in `rust/piirit-speech/build.rs`.
- **FFmpeg/x264 make jobs = define, 4.** `%{make_jobs}` → `PIIRIT_MAKE_JOBS` → `build.rs`'s `make -jN`, sb2 only; cargo's stall not seen there (10 of 10 runs; 6:05 median vs 15:38 at one). Matters only when they're built (release, submodule or recipe change). `rpm.yml` passes 4, `build-in-container.sh` defaults to it.
- **No `--target` for cargo.** Jolla's cargo pins build scripts to tooling host triple; `--target` makes whole build cross. `SB2_RUST_TARGET_TRIPLE` already sets rustc output. Whisperfish's spec passes none either.
- **`CARGO_TARGET_<HOST>_LINKER=host-gcc` inside sb2.** rustc links build scripts via `cc`, sb2 rewrites to *cross* compiler (`aarch64-meego-linux-gnu-cc: unrecognized option '-m32'`); sb2's native = `host-gcc`. Tooling gcc by absolute path fails: sb2 still rewrites its `ld` (`cannot find /lib/libgcc_s.so.1`).
- **`QT_INCLUDE_PATH`/`QT_LIBRARY_PATH` exported in `%build`**: qttypes can't exec target `qmake` in sb2. `QT_LIBRARY_PATH` = `%{_libdir}` (Qt in `/usr/lib64` on aarch64, not `/usr/lib`).
- **`%{_target_cpu}`, not `%{_arch}`**, for bundled server path.
- **`Exec=harbour-piirit`** in desktop file: invoker ignores `Exec=env FOO=bar`, so bundled server path = fallback in binary.
- **Harbour constrains name, paths, every `Requires:`**: `ci/harbour-check.sh` fails violations; `HARBOUR.md` maps them, incl. what package still breaks.
- **No bare `%` in spec comments.** SDK's older rpm expands macros in comments: `%build` → preamble starting `LANG=C`, read as tag. Host rpm 4.18 doesn't: local parse passes, SDK fails. `ci/packaging-lint.sh` checks.
