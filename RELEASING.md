# Releasing Pyreal

Pyreal is developed in a private repository. Each release is committed to the public repository,
[jacobjohnston/pyreal](https://github.com/jacobjohnston/pyreal), as one snapshot commit, and its
version tag builds and publishes the release there. Actions are turned off in the private
repository. Nothing builds on an ordinary push or pull request, and either workflow can be run by
hand from the public repository's Actions tab.

## Versions

Pyreal uses [Semantic Versioning](https://semver.org/), starting at 0.1.0, with no tie to Dereth's
version numbers.

- A minor version (0.2.0) brings new features, and may change settings or files.
- A patch version (0.1.1) only fixes things.
- A pre-release carries a suffix (`0.2.0-rc.1`) and is published as a GitHub pre-release.
  A preview is the pre-release whose suffix is `-preview.N` (`0.5.0-preview.2`).
- Between releases the version ends in `dev`, so a test build never carries a release's number. It
  is never tagged, and the Release workflow refuses it.

Each of these is newer than the one above it, to the client's update check too:

| Version | When |
|---|---|
| `0.6.5` | the last release |
| `0.6.6-dev` | from right after that release |
| `0.6.6-preview.1` | the first preview |
| `0.6.6-preview.1.dev` | from right after that preview |
| `0.6.6-preview.2` | the second preview |
| `0.6.6` | the release |

The `dev` version after a release is the next patch's. When the next release turns out to be a minor
one, its first preview or the release itself moves to that number (`0.7.0-preview.1`).

### RynthSuite's unported rows

RynthSuite's windows can show what Pyreal hasn't ported yet: the Settings window's greyed rows
with their Not ported yet badges, the X/Y counts on tabs that still miss something, the summary
band with Hide not-ported rows, the greyed choices of a list, and the dashboard's menu items and
Translate key with nothing behind them. The client's cargo feature `rynth-unported` builds them
in. Without it they are left out and the windows close up around what works. Tabs where every
row is ported never show a count.

| Build | `rynth-unported` |
|---|---|
| `python3 build.py`, and the test builds made with it (props-build) | on |
| A preview release (`-preview.N`) | on |
| A stable release, and any other pre-release (`-rc.N`) | off |

`cargo xtask package pyreal` turns it on for a `-preview.N` version and leaves it off otherwise.
`--rynth-unported` or `--no-rynth-unported` says it outright: `build.py` passes the first, and the
Release workflow's package step passes one or the other by the version. A plain
`cargo build -p pyreal-client` leaves it off; add `--features rynth-unported` to see the rows.

Natural Edges, the option that rounds stone walls' corners, is unfinished and on hold. The cargo
feature `natural-edges` builds it in, and no build turns it on: without it the client has neither
the option, its code nor its parts of the shaders. Add `--features natural-edges` to a
`cargo build` of `pyreal-client` or `pyreal-engine-view` to work on it.

The version lives in one place, `version` under `[workspace.package]` in the root `Cargo.toml`.
Every crate inherits it, and it shows in `pyreal --version`, the app bundle and the release files'
names. The tag is the version with a `v` in front: `v0.1.0`.

## Cutting a release

1. Merge everything the release should hold into `main`.
2. Write the release's section of [CHANGELOG.md](CHANGELOG.md): a `## [0.2.0] - <date>` heading
   under `## [Unreleased]`, with one line per change, grouped by area. Add the version's link at
   the bottom.
3. Set the new version in `Cargo.toml` and run `cargo check` so `Cargo.lock` follows.
4. Commit both on `main` as `Pyreal 0.2.0`.
5. Run `cargo xtask ci prepush` on the Mac, if the pre-push hook will not (see
   [CONTRIBUTING.md](CONTRIBUTING.md)). Nothing on CI checks the Mac.
6. Push `main` to the private repository and tag it there, as the record of what was released.
   Nothing builds in the private repository.

   ```bash
   git push origin main && git tag -a v0.2.0 -m "Pyreal 0.2.0" && git push origin v0.2.0
   ```

7. Commit the release to the public repository: one commit holding `main`'s tree, on top of the
   public `main`, titled `Features and fixes for v0.2.0` with the version's CHANGELOG section as
   its body. Make it in a scratch bare repository so no private history goes with it, then tag it
   and push both.

   ```bash
   git init --bare /tmp/pyreal-public && git push /tmp/pyreal-public main:refs/private/tip
   ```

   ```bash
   cd /tmp/pyreal-public && git fetch https://github.com/jacobjohnston/pyreal.git main:refs/heads/main
   ```

   ```bash
   c=$(git commit-tree 'refs/private/tip^{tree}' -p main -F message.txt) && git update-ref refs/heads/main $c && git update-ref -d refs/private/tip && git tag -a v0.2.0 -m "Pyreal 0.2.0" main
   ```

   ```bash
   git push https://github.com/jacobjohnston/pyreal.git main v0.2.0
   ```

8. Set the next `dev` version in `Cargo.toml` on the private `main` (`0.2.1-dev`, or
   `0.2.0-preview.1.dev` after a preview), run `cargo check` and commit both files.

The Release workflow then:

- checks that the tag matches the version in `Cargo.toml`, and that it is no `dev` version;
- runs the checks from `ci.yml` (the table below);
- builds the base art pack from the commit `base-pack.toml` pins, fetched from the
  `dereth-enhanced-environment` repository with its LFS files;
- packages Pyreal on each system with `cargo xtask package pyreal` (the Mac disk image, the
  Windows zip and the Linux tarball), signing and notarizing the Mac disk image on the way, and
  starts each packaged client once (`--version`). A preview is built with `rynth-unported` and a
  stable release without it (see above). The packages build
  while the checks run;
- once the checks and every package pass, publishes a GitHub Release named `Pyreal 0.2.0` with every file, `SHA256SUMS` and its
  signature `SHA256SUMS.sig` (see Signing updates), `MANIFEST.txt`,
  `release.json`, and the version's CHANGELOG.md section as its notes.

Each client checks for a newer release every time it opens. It reads the website's copy of
the latest index, https://pyrealclient.app/release.json, named by `PYREAL_BUILD_UPDATE_URL`. When
the site does not answer with a Pyreal index, it reads `release.json` from `releases/latest/download/`
in the repository its build names (`PYREAL_BUILD_SOURCE_URL`). It reads the `product`, `version`,
`tag` and `prerelease` fields, so those stay in the index. Where the client can't update itself, its
Download button opens the site's downloads. Clients before 0.6.0 open the page the site's copy names as `page`, so that field
stays too. A client built with neither URL never checks.

The website's build copies the latest GitHub Release's `release.json` into the site and adds
`page`, so the site's copy changes when the site is deployed for a release. GitHub's latest
release is never a pre-release, the site's build refuses one, and a client is told of one only when
Get Preview Updates is on in its Settings. It then also reads the repository's ten newest releases
from GitHub and offers the newest by version, so previews need nothing of the website. Clients 0.2.0 and older read only GitHub's copy, so every release keeps publishing
`release.json`.

To see the notice from a checkout, build with an older `PYREAL_CHECK_AS_VERSION`, such as `0.1.1`,
and `PYREAL_BUILD_UPDATE_URL=https://pyrealclient.app/release.json`, or
`PYREAL_BUILD_SOURCE_URL=https://github.com/jacobjohnston/pyreal` for GitHub's copy.
`PYREAL_BUILD_UPDATE_URL` can also name a local file served with `python3 -m http.server`. The
latest answer is kept in `update-check.json` in the settings folder and shown until the next read finishes.

## Signing updates

A client updates itself from `PYREAL_BUILD_DOWNLOADS_URL` or the repository's release, and installs
only files whose checksums are signed with the release key. The `pyreal-updater` crate says how the
files are checked, swapped and put back. The key is made once, on the developer's own computer:

```bash
cargo run -p pyreal-updater --example release-key -- new ~/pyreal-release-key.txt
```

It writes the secret to the file and prints the key's fingerprint. The key is for ML-DSA-65, the
signature NIST recommends against quantum computers.

- The secret goes into the public repository's `release` environment as `PYREAL_RELEASE_KEY`,
  and a copy is kept offline. Clients accept no other key, so if it is lost, players install one
  release by hand.
- The fingerprint goes into `PYREAL_BUILD_UPDATE_KEY` in `release.yml`. While that is empty nothing
  is signed, and the clients built then open the download page.

The first release with a key is still installed by hand. The one after it is the first a client
installs itself.

To try an update from a checkout, serve a folder holding `v<version>/` with the release's files with
`python3 -m http.server`, and build with `PYREAL_BUILD_DOWNLOADS_URL=http://127.0.0.1:<port>`,
`PYREAL_BUILD_UPDATE_URL` and a `PYREAL_BUILD_UPDATE_KEY` of your own.

## What runs where

A release checks each thing once, on the cheapest system that can show it fails. The public
repository's Actions minutes are free, but the Mac's runners are the scarcest, so the Mac's own
checks run before the push.

| Check | Where | Why there |
|---|---|---|
| The rules and the docs | CI, Linux, once | They read the same source on every system |
| Every no-data test | CI, Linux | What fails off the Mac shows here, at the lowest price |
| Clippy | CI, Linux and Windows | It reads the code each system compiles alone, quickly |
| The tests of the crates with Windows code (`cargo xtask ci smoke`) | CI, Windows | Their Windows paths run nowhere else |
| The build, the tests and clippy on the Mac | The Mac, before the push (`cargo xtask ci prepush`) | The Mac is where Pyreal is made and played |
| Clippy for Windows and Linux, and the changelog | The Mac, before the push (`cargo xtask ci prepush`) | A one-system mistake fails before CI starts, and only a checkout has `main` to compare with |
| The shipped build, its packaging and that it starts | CI, each system's package job | Only the system itself can build, link, sign and start it |

## When something fails

- A check or package fails: fix it on `main`, then move the tag and push it again.

  ```bash
  git tag -d v0.2.0 && git push origin :refs/tags/v0.2.0
  ```

- The base pack job fetches the pack's LFS files with the run's token and tries four times. If it
  still fails, re-run the failed jobs.

- The publish step fails after the packages built: run the Release workflow by hand on the tag
  (Actions, Release, Run workflow, choose the tag). A rerun on a tag that already has a Release
  replaces its files and keeps its notes.

## Manual runs and caches

- Running CI by hand checks a branch, on Linux and Windows. Running Release by hand on a branch
  also packages it and keeps the packages as the run's artifacts for 7 days. Only a run on a
  version tag publishes a Release.
- Build caches are saved only by runs on `main`, and a tag's run reads `main`'s. Running CI by hand
  on `main` before tagging warms the checks' caches. Running Release by hand on `main` now and then
  also keeps the package builds cached, but it spends Mac minutes.
- The base pack is kept for 30 days as an artifact named by its pinned SHA-256
  (`base-pack-<sha256>`). A later run with the same pin, on any tag or branch, takes it instead of
  fetching the pack's LFS files (about 600 MB) and building it again.
- On Windows, `mach-dxcompiler` downloads DXC from GitHub while it builds. The workflows give its
  API call the run's token, so shared runners don't run out of unauthenticated requests.

## What the packages are

- The Mac release is `Pyreal-<version>-macos-aarch64.dmg`: `Pyreal.app` beside a link to
  Applications, in a Finder window with Pyreal's parchment picture behind large icons. The
  packager writes the window's settings itself, so a release runner makes the same window; the
  picture is `pyreal/client/assets/dmg-background.svg`, rendered by `render-dmg-background.py`
  beside it. The app is signed with the Developer ID under the hardened runtime, with Apple's
  secure timestamp. The disk image is signed, sent to Apple's notary service, and stapled once
  Apple accepts it, so it opens without a warning even offline. A rejection fails the run and
  prints Apple's log. The app is not sandboxed: notarizing does not need it, and Pyreal reads the
  player's game folder and art packs wherever they are.
- `python3 build.py` makes the same disk image locally, signed with `build.ini`'s identity and
  not notarized, and copies `Pyreal.app` out of it.
- The Windows zip and the Linux tarball are not signed. Every Windows client carries a version
  resource naming Pyreal and its version, which the packager checks, and
  `cargo xtask package pyreal --signed-client <file>` packages a copy signed elsewhere after
  checking it is the built client with only a signature added.
- The Windows zip carries NVIDIA's DLSS runtime (`nvngx_dlss.dll`) and AMD's FSR loader and
  upscaler (`amd_fidelityfx_*_dx12.dll`) beside the client, with their licences in `licences/`.
  The repository holds none of them: the release job fetches them from NVIDIA/DLSS and
  GPUOpen-LibrariesAndSDKs/FidelityFX-SDK at pinned tags, checks each SHA-256, and names the
  folders in `DLSS_SDK` and `FFX_SDK`, which `cargo xtask package` reads (`dlss` is turned on
  where `DLSS_SDK` is set; the client, built with the static CRT, links NGX's `nvsdk_ngx_s.lib`
  from it). NOTICE.txt also carries the trademark, copyright and third-party
  notices from section 9.5 of NVIDIA's DLSS Programming Guide, kept in
  `tools/xtask/src/package/nvidia-dlss-notices.txt`. Moving to a newer SDK changes the tags and
  hashes in `release.yml`, and that file if the new guide's notices differ. NVIDIA's licence asks
  for a notice to NVIDIA before a commercial release, and for DLSS to be credited.

## Mac signing secrets

These live in the public repository's `release` environment, which only `v*` tags may use, so no
other run can read them. A version tag fails without them. A run by hand on a branch packages an
ad hoc signed app that is not notarized.

| Secret | What it holds |
|---|---|
| `MACOS_CERTIFICATE_P12` | The Developer ID Application certificate and its key, exported as a `.p12`, in base64 |
| `MACOS_CERTIFICATE_PASSWORD` | The `.p12`'s password |
| `MACOS_SIGNING_IDENTITY` | The certificate's name, `Developer ID Application: <name> (<team>)` |
| `MACOS_TEAM_ID` | The Apple developer team id |
| `MACOS_KEYCHAIN_PASSWORD` | Any password, for the keychain the run makes and deletes |
| `APPSTORE_API_KEY_P8` | An App Store Connect Team API key with the Developer role, the `.p8` file's text |
| `APPSTORE_API_KEY_ID` | That key's id |
| `APPSTORE_API_ISSUER_ID` | The Issuer ID shown above the team keys |

The packager reads them as `APPLE_SIGNING_IDENTITY`, `APPLE_API_KEY_PATH`, `APPLE_API_KEY` and
`APPLE_API_ISSUER`; set those to notarize a package made by hand on a Mac.
- The Linux package is built on Ubuntu 22.04 and runs on its glibc or newer.
- No package holds game data. The base art pack is the one data file a package carries.
