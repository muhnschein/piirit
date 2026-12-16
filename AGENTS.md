# AGENTS.md

How to work on Piirit. What it is: `README.md`, `docs/`. Read `docs/BUILDING.md` before first change. User's words in chat beat this file.

## Ground rules

- Don't know how to proceed → say "I don't know", stop, ask. Mark guesses as guesses. Unknown beats confident wrong.
- Bugs: find root cause, state it. Symptom fix ≠ fix.
- Measure twice, cut once. YAGNI: fight scope creep; meet user's intent minimally, realistically. Good return on cost; no gold-plating, no unasked refactors.
- Rule here fights task → say so loudly, get user's sign-off before breaking it.
- Options → lay them out, recommend one with reasons. Implement nothing until user clearly picks.

## Done means

In this order; later step only once earlier ones hold:

1. Change implemented.
2. Tests added for it (regression test per bug).
3. Tests proven to bite: each fails with change reverted or mutated. Report how (e.g. "22/22 mutations caught"); name what headless tests can't prove.
4. `make check` green locally.
5. PR CI green, SonarQube included (quality gate, new-code coverage).
6. Device: dispatch `.github/workflows/rpm.yml` on PR branch; run RPM on test phone (see "Device tests"); give user artifact link and evidence.
7. With RPM: outline briefly what merging this PR risks and how you mitigated it.

PR opens as draft on first push. Mark ready for review only once steps 1–7 hold and their evidence is posted (visual: project thread; text: PR body).

No phone run when change can't show on phone: docs, CI, build scripts (RPM contents unchanged), tests only. Steps 6–7 skipped; PR says why.

Feature reachable from several places (chat, contact/group page, cover, quick actions) → all of them.

User tests RPM on phone; that test judges feel, lag, transitions. Say exactly what to check on device.

## Device tests

- Test phone: on the local SFOS test host via the harness's `local/run.sh` (`muhnschein-sfos-harness`, see its `local/README.md`). Its AGENTS.md rules every phone run (baseline, no blind taps, reboot, language, `clean_slate`); helpers: its README, `scripts/lib.sh`. Test accounts only. Never run fork or others' PR code there: any run can root phone.
- Every run starts from named state; `state.txt` records it plus RPM name and sha256:
  - `clean`: `reset`: quit app, drop sailjail grant, `rpm -e`, reset dconf `/apps/harbour-piirit/`, delete `~/.local/share/piirit/piirit`, `~/.config/piirit/piirit`, `~/.cache/piirit/piirit` (and unsandboxed `harbour-piirit` dirs); install.
  - `fixture:NAME`: `clean`, then restore data snapshot (dirs plus dconf) saved with `fixture_save`.
  - `upgrade:FROM`: release FROM plus fixture, then install build over it. Required when change touches stored data or settings.
- Footprint check (`fs_mark`, `footprint`): file app touched outside known dirs → add to reset or fail run. Leftovers taint results.
- Before/after: same start state, same steps.
- Motion or timing change: launch with `FRAMELOG`, report `frames` (fps, slow frames, worst gap per animation). Never measure frames while recording: recorder slows compositor.
- Privacy: user stays muhnschein, nothing more. Harness output leaves the test host only scrubbed, through its `local/publish.sh` (no location, addresses, device or network ids; its AGENTS.md "Privacy"). Evidence only from those files (crops, GIFs, charts made from them OK); never type identifiers in. No invite links, login links, QR codes. Location tests: harness fake places only, never real fix.
- Interop with other Delta Chat clients (what Android or Desktop shows of Piirit's messages, calls): harness pools `-d and` (Android emulator, Delta Chat Android from its release APK) and `-d desk` (Delta Chat Desktop), peers via `peers_from`; its AGENTS.md "Devices", `local/README.md` "Android emulator". Emulator decodes video in software: plays there ≠ plays on a phone.
- Harness proves function and frame timing. Feel, lag, transitions stay user's call on device.

## Local checks

- `git submodule update --init --depth 1` before first build (FFmpeg, x264). x264 comes from `code.videolan.org`; sandbox must allow it, else `piirit-shim` (all QML tests) doesn't build.
- Missing optional tool = SKIP locally, FAIL in CI. Say which steps skipped.
- Local failure → rerun on untouched `main` before calling it environment.
- Iterating → run only what change touches: `cd rust && cargo nextest run -E 'binary(qml_gallery)'`. Tests loading changed QML file: `grep -l GalleryPage.qml rust/piirit-shim/tests/`. Before every push: full `make check`. CI runs everything (docs-only PR: no Rust jobs).
- `make check` gates catch device-only breakage (Rust 1.75, Cargo.lock v3, Qt 5.6 QML, shaders, lints, spec, Harbour); reasons in BUILDING.md. Gate red → fix code, never loosen gate.
- Tests wait on signals or conditions, not fixed sleeps or wall-clock asserts (those flake on loaded runners).
- New dependency must earn its keep: well maintained, widely used, more than someone's pet project, builds at Rust 1.75. Add row to BUILDING.md dependency table saying why.

## UI and words

- Silica stock components, built like existing pages (e.g. chat's `PageHeader`). Jolla app has same feature (Gallery, Camera) → match it. Delta Chat apps = reference for features.
- "Design first" / "no PR yet" → mockup on canvas, wait for approval, then code.
- Every `qsTr()` string: PROJECT.md "The words on screen". Changed strings → `scripts/update-translations.sh`, fill all catalogs.
- QML tests stub Silica, no layout: looks unproven until device test. Say so.
- Phone = battery: no always-running animations, timers, polling; stop work when app is in background.

## Comments and docs

- Caveman-full = drop articles, filler, pleasantries, hedging. Fragments OK, short words. Identifiers, paths, code, errors exact. E.g. "`rust/Cargo.lock` stays v3: SDK cargo 1.75 can't read v4."
- Code comments, `docs/*.md`, this file: caveman-full, rules in BUILDING.md "Comments".
- Default: no comment. One only for constraint, external quirk, invariant code can't show; one line where possible, four max. Applies to new and touched code; trim old long comments when changing that code anyway, no sweep.
- `README.md`, `CHANGELOG.md`, `changelog.d/`, release notes, forum posts: plain prose for users, as short and to the point as possible.
- User-visible change → new file `changelog.d/<PR number>.md`, same PR, added once draft PR exists (never guess number). First line `new` (feature; feature plus fixes too) or `other`, then one or more `- ` entries with PR link, as in `CHANGELOG.md`. Never edit `CHANGELOG.md` outside a release: own file per PR = no merge conflicts. Format: `scripts/changelog-draft.sh`.
- No plans, research notes, scratch files in repo.

## Git and PRs

- One branch, one PR per task. Stacked PR only when asked.
- Unrelated finding → tell user; separate PR or issue, not this PR.
- Commit and PR titles: Conventional Commits, plain language, say outcome: `fix(cover): faces no longer turn into white squares`. Types `feat` `fix` `perf` `refactor` `test` `docs` `ci` `build` `chore`; scope = app area or subsystem (`chat`, `calls`, `rpm`, …). Body says why, plain prose; brief, to the point.
- PR body: the problem in a sentence or two, then how you fixed it. End with the model and harness that did the work.
- PR body describes PR as it is now. Updating it → rewrite to current state: no history, no earlier rounds or variants, no earlier runs.
- Final diff: no debug logging, no leftovers.
- Evidence shown, not just described (visual: files in project thread; text: PR body):
  - UI → before/after device screenshots.
  - Transitions, motion, feel, lag → before/after GIF or mp4. GIF from harness mp4 via `ffmpeg`.
  - Performance → before/after chart (image), numbers in table beside it. Frame timing from separate `frames` run: recording slows compositor.
  - Non-visual proof (tests, mutations, logs) → text.
- Evidence never on GitHub: no `evidence/` branches, no uploads to PR, no assets in `main` or PR branch.
- Flaky test → find and fix cause. Never add retries (nextest runs none by design: pass on second try = defect). Never re-run CI until green and call it done. Never skip test or loosen assert. One re-run OK only for infra failure before any test ran (runner lost, apt mirror timeout); say so.
- Merge only on user's explicit go. Merge commit, not squash/rebase.
- Before asking for merge go: `main` moved since PR's last green run → merge `main` in, CI green again. Each PR green alone ≠ merge green (#211 + #216 broke `main`). GitHub enforces it too ("Require branches to be up to date").

## Releases

- Only on user's go. Latest `main` commit green first, Sonar included: check main, not just PR.
- Strict semver: nothing breaking → minor.
- Steps: BUILDING.md "Cutting a release". Harbour upload stays with user.

## Subagents

- Delegate only with tight, written scope.
- Models: only ones on cost/intelligence Pareto frontier ([Artificial Analysis](https://artificialanalysis.ai/), [Slopalytics](https://slopalytics.com/)). Dominated model = don't use. Cheapest frontier model that does the job well. If user names model for task, use that.
- Cheap-model output gets strong-model review: cheap models dropped facts, inverted conditions.

## Reporting

- Replies to user: caveman-full (see Comments and docs).
- Lead with result. Say what was verified, what wasn't, what is guess.
- Non-green step → name it and why. Never hide.
- Forum bug report → search GitHub issues first, link match.
