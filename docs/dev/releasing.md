# Releasing (#184)

Pushing a `v*` tag runs the **Release** workflow ([`.github/workflows/release.yml`](../../.github/workflows/release.yml)). It builds the app on Linux, macOS and Windows, packs each build with the Starter library into a **Release archive**, checks that the Linux archive launches with its Starter library, and publishes everything to a GitHub release. The app keeps its working name (`openbible`, "Open Bible Software") until the product is named (#1).

## What a release publishes

| Asset | From | Used by |
|---|---|---|
| `openbible-<tag>-x86_64-unknown-linux-gnu.tar.gz` | `build` (ubuntu-latest) + `package` | Linux users |
| `openbible-<tag>-aarch64-apple-darwin.tar.gz` | `build` (macos-latest, Apple silicon) + `package` | macOS users |
| `openbible-<tag>-x86_64-pc-windows-msvc.zip` | `build` (windows-latest) + `package` | Windows users |
| `<id>.obr` for every Starter Resource, `starter-manifest.json` | the `starter` workflow | **Download Starter library** (`releases/latest/download/`, [Starter library](starter-library.md)) |
| `CHANGES-<id>.md` for every CC BY source | the `starter` workflow | the About Tab's change record link ([Credits](credits.md)) |
| `starter-build-report.md` | the `starter` workflow | reviewers; also the release notes |
| `SHA256SUMS` | `package` | Update now (#276) checks the archive against it before installing; checking a download by hand |
| `SHA256SUMS.minisig` | `package`, only once the `MINISIGN_SECRET_KEY` secret exists | Update now checks it with the public key compiled into the app ([Release signing](#release-signing)) |

The release notes are a short header and the Starter build report.

## What is in a Release archive

One folder, named like the archive:

```text
openbible-<tag>-<target>/
  openbible            (openbible.exe on Windows; mode 0755 in the .tar.gz)
  LICENSE-APACHE
  LICENSE-MIT
  openbible-install.json   {"kind": "archive"}: Update now may replace this folder in place (#276)
  starter/             the whole of dist/starter/: starter-manifest.json, every .obr,
                       search/, aliases/, CHANGES-<id>.md, starter-build-report.md
```

`starter/` beside the executable is the second place the app looks for a bundled Starter library ([Starter library](starter-library.md#finding-the-bundle)), so an unpacked archive needs no setup: on the first launch the app copies every Starter Resource, its prebuilt Search index caches and alias caches into the user's Library. The archive does not depend on where it is unpacked.

`cargo xtask release-archive` writes it. An unpacked archive updates itself: Help → Check for updates (and, with the setting on, every launch) asks the GitHub releases API for the latest release, and Update now downloads the archive for its platform, checks it against `SHA256SUMS`, backs up the User database and renames the new files into place ([ADR 0017](../adr/0017-the-app-may-ask-github-for-its-latest-release-and-replace-its-own-release-archive.md), [Update check and Update now](updates.md)). So the archive names must stay `openbible-<tag>-<target>.<tar.gz|zip>`.

Before packing it checks that `starter-manifest.json` parses and that every `.obr` it lists is present with the `file_sha256` it names, so a broken artifact never ships.

## How the workflow fits together

| Job | Runs on | Does |
|---|---|---|
| `starter` | ubuntu-latest | Calls [`starter.yml`](../../.github/workflows/starter.yml) (`workflow_call`): `cargo xtask starter --check-determinism`, diffed against the previous release's manifest, uploaded as the `starter-library` artifact. The Starter library is built once and reused, never rebuilt per platform. |
| `build` | ubuntu, macos, windows | `cargo build --release --locked -p openbible`, uploaded as `app-<target>`. Runs alongside `starter`. |
| `package` | ubuntu-latest | For a pushed tag, fails unless the tag is `v` + the workspace version (the app compares release tags with its own version). Downloads `starter-library` and the three `app-*` artifacts; `cargo xtask release-archive` for each target; `xvfb-run cargo xtask release-smoke` on the Linux archive; copies the Starter assets beside the archives, writes `SHA256SUMS`, signs it when the signing secret exists, and uploads them all as the `release-assets` artifact (plus `release-smoke-screenshot`). |
| `publish` | ubuntu-latest | Only for a pushed `refs/tags/v*` (`github.event_name == 'push'`); a `workflow_dispatch` on a tag stays a dry run. Downloads `release-assets` and creates the GitHub release (`--verify-tag`), or uploads with `--clobber` if the release already exists. The only job with `contents: write`. |

The `starter` workflow no longer runs on tags or publishes anything itself: it still runs on pull requests that touch the lock or the pipeline, on `master` after such a change is merged (so the README's Starter badge shows `master`'s status), and when the `release` workflow calls it.

### The launch check

`cargo xtask release-smoke <archive>` unpacks the archive into `target/release-smoke/`, then runs its `openbible` with every data path in a fresh folder (`OBS_LIBRARY`, `OBS_USER_DB`, the Search and alias caches, the SWORD folders, `HOME` and `XDG_*`), no `OBS_STARTER_DIR`, and a Starter download source that does not exist, so the Library can only come from `starter/` beside the binary. `OBS_SHOT` makes the app save its 60th frame and close. The check fails unless the app exited cleanly, the screenshot has a size, and every Resource in the archive's `starter-manifest.json` is in the new Library byte for byte with each of its prebuilt Search index caches. In CI it runs on Linux under `xvfb-run`; it works on a desktop with a display too:

```sh
cargo xtask starter                                   # or download the starter-library artifact into dist/starter
cargo build --release -p openbible
cargo xtask release-archive --bin target/release/openbible --name openbible-dev-local
cargo xtask release-smoke dist/release/openbible-dev-local.tar.gz --shot /tmp/first-launch.ppm
```

### The update check end to end

`cargo xtask update-e2e` (CI job `update-e2e` on all three OSes; Linux under `xvfb-run`) builds the app as this version and as the next patch version (`OBS_BUILD_VERSION`), packs both as Release archives with a one-Bible Starter library, installs the first, serves the second from a mock release source on localhost (`OBS_UPDATE_URL`), and runs Check for updates, Update now and Restart now. It passes when the next version runs from the same folder with the User database and the Library intact and a Before-update backup taken. See [Update check and Update now](updates.md).

## Release signing

The app verifies a detached [minisign](https://jedisct1.github.io/minisign/) signature of `SHA256SUMS` before it trusts any checksum in it, with the public key compiled into it ([ADR 0017](../adr/0017-the-app-may-ask-github-for-its-latest-release-and-replace-its-own-release-archive.md)). Until the key exists, releases have `SHA256SUMS` only, the app checks that alone, and the update notice says "Release signing is not set up yet". To set it up (a maintainer, once, on a trusted computer; minisign 0.11 or later: `brew install minisign`, `apt install minisign` or `winget install minisign`):

```sh
# 1. The key pair. -W: no password, because the secret key lives in an Actions secret; keep
#    the file itself offline (a password manager), never in the repository.
minisign -G -W -p openbible-release.pub -s openbible-release.key

# 2. The secret key for the release workflow (it signs SHA256SUMS in the `package` job).
gh secret set MINISIGN_SECRET_KEY -R inhesrom/openbiblesoftware < openbible-release.key

# 3. The public key into the app: the second line of openbible-release.pub (it starts `RW`)
#    becomes RELEASE_PUBLIC_KEY in crates/engine/src/updates.rs:
#      pub const RELEASE_PUBLIC_KEY: Option<&str> = Some("RW...");
#    Update the test that asserts it is None (updates_tests.rs), the update notice's
#    CHECKSUM_NOTE and the ADR's "until then", and commit the public key (it is public).
tail -n 1 openbible-release.pub

# 4. Check a signed release by hand.
minisign -Vm SHA256SUMS -p openbible-release.pub
```

The first release after step 3 must be signed: an app with the key refuses an unsigned `SHA256SUMS`. Apps released before it keep checking checksums only, so publish the key in a release before relying on it. Rotating the key means a release signed with the old key that carries the new public key.

A pull request from a fork has no secrets, so its dry run skips the signing step; so does every run until the secret exists.

## Dry runs

**Actions → Release → Run workflow** (`gh workflow run release.yml --ref <branch>`) runs everything except `publish`, even when `--ref` is a `v*` tag (only the `push` event publishes); its `ui` input builds the GPUI app instead ([A GPUI release candidate](#a-gpui-release-candidate-400)). The archives are named `openbible-dev-<sha7>-<target>` (`openbible-dev-<sha7>-gpui-<target>` for GPUI) and land in the run's `release-assets` artifact with the Starter assets. Pull requests that change `release.yml`, `starter.yml` or `xtask/src/release.rs` run the same dry run.

## A GPUI release candidate (#400)

Until the cutover (#401, ADR 0025) every tag and every pull request builds the egui app. A
GPUI release candidate is a dry run asked for by hand:

- **Actions → Release → Run workflow**, `ui: gpui` (`gh workflow run release.yml --ref master -f
  ui=gpui`): the `build` jobs build `cargo build --release -p openbible --no-default-features
  --features gpui` (on Linux with GPUI's build dependencies), the archives are named
  `openbible-dev-<sha7>-gpui-<target>`, and the Linux archive's `release-smoke` launch runs
  under Xvfb with Vulkan (Mesa's lavapipe). Nothing is published.
- **Its own version:** the `version` job gives every build `OBS_BUILD_VERSION=<workspace
  version>-gpui.<run number>` (`0.2.0-gpui.17`), and `release-smoke --version` checks the Linux
  archive reports it. Help → About, `openbible --version`, the log's "started" line and Crash
  reports name it, so a candidate is never mistaken for the egui release of the same number.
  A candidate's Update check offers only a newer candidate, never a release
  (`obs_engine::updates::GPUI_CANDIDATE`): `0.2.0-gpui.17` sorts before `0.2.0`, and an egui
  release published during the trial would otherwise replace the candidate with the egui app.
- **`macos_sign: true`** (`-f macos_sign=true`) signs the macOS executable with a Developer ID
  (hardened runtime, timestamp) and notarizes it with `notarytool` before it is packed. It needs
  six repository secrets, and fails without them: `APPLE_CERTIFICATE_P12_BASE64` (the
  Developer ID Application certificate and key as a base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`,
  `APPLE_SIGNING_IDENTITY` (`Developer ID Application: Name (TEAMID)`), `APPLE_ID`,
  `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD` (an app-specific password). A bare executable cannot
  be stapled: Gatekeeper looks the notarization up online at its first launch. The option works
  for an egui dry run too; a tag push never signs until #1 decides.
- Installers (dmg, msi, AppImage) are not built: they wait for #1 ([Not yet](#not-yet)). A
  release candidate is the Release archive, unpacked.

### The owner's release-candidate checklist

1. **Build it:** `gh workflow run release.yml --ref master -f ui=gpui -f macos_sign=true`
   (without `macos_sign` until the Apple secrets exist). Wait for the run to be green: the
   three `build` jobs, the `package` job (its Linux archive must launch, with its Starter
   library, under Xvfb) and the signing step on macOS if asked. Download the run's
   `release-assets` artifact (`gh run download <run> -n release-assets`) and its
   `release-smoke-screenshot` (the Linux archive's first frame: it must show the GPUI app).
2. **On each system** (macOS on Apple silicon, Windows 10/11 x64, Linux x64 with a desktop; on
   each, a user account that has used the egui app, so its Library and User database are
   there). **Back up first:** in the egui app, File → Back up & restore… → Back up now, or copy
   the app's data folder. A candidate whose User database format is newer upgrades it, and the
   published egui release then refuses to open it until that Backup is restored:
   1. **Install:** unpack `openbible-dev-<sha7>-gpui-<target>.<tar.gz|zip>` somewhere new.
      - macOS, unsigned: `xattr -dr com.apple.quarantine <folder>` or right-click → Open;
        signed and notarized: downloaded with a browser, it opens with a double click and no
        warning. Check the signature with `codesign -dvvv <folder>/openbible`
        (`Authority=Developer ID Application: …`, `flags=0x10000(runtime)`, a `Timestamp=`)
        and the notarization with `xcrun notarytool info <submission id> --apple-id … --team-id
        … --password …` (`status: Accepted`; the id is in the signing step's log, which fails
        on anything else). Not `spctl -a -t exec`: it judges app bundles and
        can reject a bare executable that is notarized.
      - Windows: SmartScreen warns (unsigned): More info → Run anyway.
   2. **First launch:** it opens within a few seconds, at the window's default size, with the
      menu bar, the toolbar and the Workspace the egui app left (the Last session). Help →
      About names the version. Change the Workspace (open a Tab, scroll a Bible), quit and
      launch again: it opens as changed, as the egui app does. The candidate writes the Last
      session as egui does (within a second of a change, and at quit), so the egui app opens
      the same Workspace next.
   3. **Every surface once:** open each Tab kind, Guide and Tool from the Tools menu and the
      toolbar, the View windows (Theme editor, Fonts, Highlight styles, Visual filters,
      Customize toolbar…), Settings, Keyboard shortcuts, Copy verses, Back up & restore, the
      User guide, Report a problem; each shows its content (not blank), and nothing closes the
      app. `cargo xtask gpui-smoke`'s screenshots (the CI job's `gpui-smoke-shots`) show what
      each should look like on Linux.
   4. **Reading:** scroll a Bible fast (wheel, Page Down, the thumb) and drag a selection;
      text is crisp at the display's scale (Retina, Windows 150 %), Hebrew runs right to left.
   5. **Windows:** float a Tab (Window → Float in new window), move it to a second display if
      there is one, dock it back. Float a Tab again, move it, quit with the floating window
      open and launch again: the floating window opens where it was.
   6. **Keyboard and screen reader:** Tab moves through the controls; with VoiceOver (macOS),
      NVDA and Narrator (Windows) or Orca (Linux) the focused control's name is read (#398 has
      the audit). On Windows, NVDA and Narrator reach the window's content only once focus has
      left it and come back (Alt+Tab away and back; an upstream bug,
      [accessibility.md](accessibility.md)): record whether it works after that.
   7. **Crash reports and logs:** Help → Open log folder shows `openbible.log` with this
      launch's "started on" line; Help → Report a problem… shows the report and Save report as
      zip… saves a zip with the log; Help → Save diagnostics as zip… works.
   8. **Update check:** Help → Check for updates… answers without an error and finds no
      update: a candidate is offered only a newer candidate, and none is published, so it
      never offers the published egui release (nor one tagged during the trial). Nor is it
      offered the cutover release: install that by hand at the end of the trial. Update now on
      GPUI (download, swap, restart, data kept) is checked by CI's `update e2e (<os>, gpui)`
      jobs on the three systems, from vN to vN+1 served by a mock release source: record
      their run on the candidate's sha.
   9. **Quit** with Cmd+Q / Alt+F4 / the window's close button; launch again: the app opens as
      it was left. Then scroll a Bible to another chapter and, within a few seconds, end the
      app without quitting (`kill -9`, Task Manager → End task): launched again, it opens at
      that chapter (the Last session is written within a second of a change, as egui's).
3. **Record** the run's link, the sha, each system's version, and any bug (filed as an issue
   with the `ui-review` label) in the cutover comment on #400; the cutover (#401) waits for
   all three systems to pass and the two weeks of everyday use (ADR 0025, rule 9).

## Cutting a release

1. Make sure `master` is green, including a Release dry run on it.
2. Bump `version` in the workspace `Cargo.toml` to the tag's version: the `package` job fails a tag that does not match it, since the app compares release tags with its own version.
3. `git tag -a vX.Y.Z -m "vX.Y.Z" && git push origin vX.Y.Z` (a maintainer does this; the release workflow publishes from the tag).
4. Check the release page: three archives, every `.obr`, `starter-manifest.json`, the `CHANGES-*.md`, `starter-build-report.md` and `SHA256SUMS`. `releases/latest/download/starter-manifest.json` now resolves, so **Download Starter library** works for source builds.

A tag that fails part way can be re-run (`gh run rerun`); `publish` uploads over an existing release with `--clobber`. The next release's `starter` job diffs against this release's `starter-manifest.json`, so a removed text-unit id fails the build (#20 decision 2).

## Not yet

These wait for the packaging decisions in #1 (marked `TODO(#1)` in the workflow and in `xtask/src/release.rs`):

- **Code signing.** A tag's archives are signed on no platform (release signing of `SHA256SUMS` is [above](#release-signing)); only a dispatch signs, on request, and only the macOS executable (`macos_sign`, [A GPUI release candidate](#a-gpui-release-candidate-400)). macOS Gatekeeper refuses a release's unsigned, quarantined binary downloaded by a browser: remove the quarantine with `xattr -dr com.apple.quarantine openbible-<tag>-aarch64-apple-darwin` or open it with right-click → Open. Windows SmartScreen warns on first run.
- **Notarization** for macOS on a tag (a dispatch notarizes on request, with `macos_sign`), and an `.app` bundle (`Contents/Resources/starter/` is already a place the app looks).
- **Installers**: msi, dmg, AppImage/deb. They must bundle the whole of `dist/starter/` ([ADR 0007](../adr/0007-starter-library-is-copied-into-the-library-from-a-bundle-or-the-release.md)). Each becomes a new `kind` of the install marker that Update now knows how to replace (a whole `.app` bundle, a quiet `msiexec`, the AppImage file; [ADR 0017](../adr/0017-the-app-may-ask-github-for-its-latest-release-and-replace-its-own-release-archive.md)); until then Update now offers only the download page for them.
- **More targets**: Intel macOS (`x86_64-apple-darwin`), Linux and Windows on ARM.
