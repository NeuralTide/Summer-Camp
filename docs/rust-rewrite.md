# Rust rewrite

Summer Camp is being rebuilt as a native Rust app on [GPUI](https://www.gpui.rs/)
for Linux, Windows and macOS. The TypeScript packages stay in place and keep
working until each piece has a Rust replacement; both read and write the same
data directory (`~/.metaharness`) in the meantime.

## Crates

| Crate | Replaces | State |
| --- | --- | --- |
| `crates/camp-core` | `packages/core` schema, grading, srs, progress, store | Ported, including lesson/practice/quiz sessions, source archives, quote location and provenance. |
| `crates/camp-theme` | the `:root` tokens in `packages/ui/src/styles/app.css` | Ported. Component-level values are ported with each component. |
| `crates/camp-engine` | `packages/server`, `packages/mcp` | Course lifecycle, study sessions, grading, prompts, import/export, authoring jobs with cancellation and per-build driver/model/effort overrides, the setup interview, the developer fixture and probe, and the MCP server (`summer-camp mcp`). |
| `crates/camp-app` | `packages/ui` | Every web screen is ported: Library, Build (setup interview), Transfer, Profile, Settings, Course (path map, build log, rail, quiz setup, About tab, outline editor), the lesson player with all nine exercise types, the tutor dock (streamed replies) and source viewer, and Results. Home is new: a chat-first page with a Continue card, replacing the web app's jump to the last course. Sources/claims, lecture and widget pages are native additions. |
| `crates/camp-ui` | shared web components | Component library: fonts, SVG icons, buttons, cards, controls, input, overlays, sidebar, markdown (inline styling, links, tables, `$…$`/`$$…$$` maths kept in the text flow, `.article--compact`) and native TeX via latex_rust; the course map (FieldPath) and confetti. The gallery and parity binaries are minimal. |
| `crates/camp-harness` | `packages/harness` | CLI drivers, discovery, process streaming and cancellation; fake-CLI integration tests. Not yet connected to the desktop app. |
| `crates/camp-voice` | local voice teacher | Audio, local service discovery, STT/TTS clients, optional local LLM, turn-taking and streaming speech. Not yet connected to the desktop app. |
| `crates/camp-widgets` | agent-authored interactions | Typed widget/lecture specs, validation, Rhai sandbox and playback state. Native rendering remains to be connected. |
| `crates/camp-graph` | learner knowledge graph | Local SQLite graph, ingestion, mastery, queries and export. Not yet connected to the desktop app. |
| `crates/camp-sfx` | UI sound effects | Bundled cues and playback. Not yet connected to desktop actions. |

`cargo test --workspace` includes `camp-core/tests/compat.rs`, which loads a
real TS data directory (`CAMP_COMPAT_DIR`, else `~/.metaharness`) and fails if
any course or progress file changes on a parse and re-serialise.

## Rules for the UI port

- **Every length goes through `camp_theme::Len::px()`** (`style::len` / `style::css`
  in the app). The web app renders at `zoom: 1.5`; that factor lives in one place.
- **Screens use components, components use tokens.** No colour or length
  literal in a screen. A value written inline in `app.css` is ported into the
  component that owns it, with `css(...)`.
- **When `app.css` changes, `camp-theme` changes in the same commit.**
- Parity is checked by screenshot, not by eye: `tools/parity.sh` (see
  Verifying the native app). Not in CI yet.
- **Borders go through `style::bw`**, which floors to whole pixels the way
  Chromium does (a 1.5px border is 2 on screen at zoom 1.5, not 2.25).
- **Disabled buttons mix their colours against `Physics::surface`** (a card's
  cream by default; pass `.surface(color::PAPER)` on the white page). GPUI
  fades each layer and paints a shadow under the whole box, so plain opacity
  shows the ledge through the face.

## Known gaps and workarounds

- **Fonts.** The desktop shell now registers camp-ui's embedded static
  Instrument Sans and IBM Plex Sans/Mono faces. The web app loads Plex through
  `@fontsource`. Static instances avoid GPUI's Linux variable-weight limitation.
- **Zero-blur shadows.** GPUI's shadow shader paints nothing at blur 0; CSS
  draws a hard edge. `style::shadow` substitutes a 0.05px blur.
- **`xattr` patch.** gpui 0.2.2 pulls `xattr 0.2.3`, which reads
  `libc::ENOATTR` on Linux; current libc only has `ENODATA` there.
  `patches/xattr` is that crate with the one constant fixed, wired in through
  `[patch.crates-io]`. Remove it when gpui drops the dependency.
- **Icons.** camp-ui embeds SVG icons, and the desktop sidebar uses them.

## Packaging

Installers are built with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager)
from `Packager.toml` at the repo root. Everything else lives in `packaging/`.

| Platform | Output (in `target/packager/`) | Signed when |
| --- | --- | --- |
| Linux x86_64 | `summer-camp_<v>_amd64.deb`, `summer-camp_<v>_x86_64.AppImage`, `summer-camp-<v>-x86_64-linux.tar.gz` (release only) | never; checksums in `SHA256SUMS.txt` |
| Windows x64 | `Summer Camp_<v>_x64-setup.exe` (NSIS, per-user, no admin), `Summer Camp_<v>_x64_en-US.msi` (WiX) | `WINDOWS_CERTIFICATE` secret set |
| macOS universal | `Summer Camp_<v>_universal.dmg` holding `Summer Camp.app` (arm64 + x86_64) | `APPLE_SIGNING_IDENTITY` secret set; ad-hoc otherwise |

App id `io.github.neuraltide.SummerCamp`, product name "Summer Camp", binary
`summer-camp`, version from `[workspace.package]`.

### Why cargo-packager

- **cargo-packager** (CrabNebula, the Tauri bundler extracted for any Rust
  app) makes every format we want from one config: deb, AppImage, pacman,
  NSIS, WiX MSI, .app and .dmg, with icons, desktop entry and macOS signing
  and notarization built in. Chosen.
- **cargo-dist** is built for CLI tools: tarballs/zips, shell and PowerShell
  installers, MSI, Homebrew. It makes no .app bundle, .dmg or AppImage, which
  a GUI app needs.
- **cargo-bundle** makes .app, .deb and an experimental MSI, but no AppImage,
  .dmg or NSIS, and has had little maintenance.

It reads `Packager.toml` rather than `[package.metadata.packager]` so the
config stays out of `crates/camp-app/Cargo.toml`. The cost is that the
version is written twice: `packaging/sync-version.sh` copies the workspace
version into `Packager.toml` and the AppStream metainfo, and CI
(`packaging-config` job, and the release `version` job) fails when they drift
or when a release tag does not match.

### Files

| Path | What |
| --- | --- |
| `Packager.toml` | formats, icons, deb depends, desktop template, NSIS/WiX/DMG options |
| `crates/camp-app/build.rs` | embeds `summer-camp.ico` in the Windows exe (winresource, Windows hosts only) |
| `packaging/icons/summer-camp.svg` | icon source (palette from `camp-theme`); `render.sh` regenerates `png/`, `.ico`, `.icns` (needs rsvg-convert + Pillow); outputs are committed |
| `packaging/linux/summer-camp.desktop.hbs` | desktop entry, used for both .deb and AppImage |
| `packaging/linux/io.github.neuraltide.SummerCamp.metainfo.xml` | AppStream metadata (`appstreamcli validate` passes) |
| `packaging/linux/AppRun`, `repack-appimage.sh` | replace the AppImage's generic AppRun (see Runtime below) |
| `packaging/linux/install-build-deps.sh` | apt packages for building on Debian/Ubuntu |
| `packaging/macos/configure.sh`, `adhoc-sign.sh` | CI: Developer ID signing if the secret exists, else ad-hoc sign before the .dmg is made |
| `packaging/windows/configure.ps1` | CI: import the .pfx and set its thumbprint if the secret exists |
| `packaging/flatpak/io.github.neuraltide.SummerCamp.yml` | experimental Flatpak manifest, not built in CI (see Gaps) |
| `.github/workflows/ci.yml` | Node typecheck/test; rustfmt (advisory); clippy `-D warnings` and tests on Ubuntu, Windows, macOS; packaging version check |
| `.github/workflows/release.yml` | on `v*` tags: build all installers and attach them to a draft release; manual runs keep them as workflow artifacts |

### Building installers locally

Install the packager once: `cargo install cargo-packager --locked` (0.11.8
is what CI pins). Then, on each OS:

```bash
# Linux (Debian/Ubuntu deps: packaging/linux/install-build-deps.sh)
cargo build --release -p camp-app
cargo packager --config Packager.toml --release --formats deb,appimage
packaging/linux/repack-appimage.sh target/packager/*.AppImage
```

On distros with a newer binutils than linuxdeploy's (Arch, Fedora 40+),
linuxdeploy's bundled `strip` fails on `.relr.dyn` sections; set
`NO_STRIP=1` for the `cargo packager` step. A binary built on such a distro
also needs its glibc (Arch: 2.44) at runtime, which is why releases build on
ubuntu-22.04 (glibc 2.35, matching the deb's `libc6 (>= 2.35)`).

```powershell
# Windows: MSVC + Windows SDK (for fxc.exe)
cargo build --release -p camp-app
cargo packager --config Packager.toml --release --formats nsis,wix
```

```bash
# macOS: universal binary, then bundle
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release -p camp-app --target aarch64-apple-darwin
cargo build --release -p camp-app --target x86_64-apple-darwin
mkdir -p target/universal-apple-darwin/release
lipo -create -output target/universal-apple-darwin/release/summer-camp \
  target/{aarch64,x86_64}-apple-darwin/release/summer-camp
cargo packager --config Packager.toml --release --target universal-apple-darwin \
  --binaries-dir target/universal-apple-darwin/release --formats app,dmg
```

To release: bump `[workspace.package].version`, run
`packaging/sync-version.sh`, commit, tag `vX.Y.Z`, push the tag. The workflow
drafts a GitHub release with every installer and `SHA256SUMS.txt`; review and
publish it by hand.

### Toolchains per OS

- **Linux.** GPUI renders with Vulkan (blade) and supports Wayland and X11.
  Build deps (Debian names): `libxkbcommon-dev libxkbcommon-x11-dev
  libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libfontconfig-dev
  libfreetype-dev libasound2-dev libssl-dev libzstd-dev clang cmake pkg-config`
  (the GPUI subset of Zed's `script/linux`, plus ALSA for audio). Arch:
  `libxkbcommon-x11 wayland vulkan-icd-loader fontconfig alsa-lib`. At
  runtime the binary links ALSA (libasound), libxcb, libxkbcommon and libxkbcommon-x11, and
  dlopens libwayland-client and libvulkan; the user needs a working Vulkan
  driver (Mesa or the vendor's).
- **macOS.** Full Xcode, not just the Command Line Tools: GPUI's build script
  compiles its Metal shaders with `xcrun -sdk macosx metal`/`metallib`, and
  uses bindgen (libclang). From Xcode 26 the Metal toolchain is a separate
  download (`xcodebuild -downloadComponent MetalToolchain`); the release job
  pins `macos-14` (Xcode 15) where it is built in. GPUI's `runtime_shaders`
  feature avoids the build-time compile if that becomes a problem. Minimum
  macOS is 10.15.7 (`Packager.toml` and `MACOSX_DEPLOYMENT_TARGET`).
- **Windows.** MSVC toolchain (Visual Studio Build Tools, "Desktop
  development with C++") and a Windows 10/11 SDK. GPUI renders with
  DirectX 11 and, in release builds only, compiles its HLSL shaders with the
  SDK's `fxc.exe`, found through `GPUI_FXC_PATH`, `PATH`, or one hard-coded
  SDK version (`10.0.26100.0`); the release job sets `GPUI_FXC_PATH` to the
  newest SDK on the runner. Debug builds and `cargo test` do not need it.

### Signing

All optional; each platform ships unsigned when its secrets are absent.

- **macOS:** `APPLE_SIGNING_IDENTITY` ("Developer ID Application: … (TEAMID)"),
  `APPLE_CERTIFICATE` (base64 .p12) and `APPLE_CERTIFICATE_PASSWORD`; add
  `APPLE_ID`, `APPLE_PASSWORD` (app-specific) and `APPLE_TEAM_ID` to
  notarize. Without them the .app is ad-hoc signed so Apple Silicon will run
  it; users approve it once under System Settings → Privacy & Security.
- **Windows:** `WINDOWS_CERTIFICATE` (base64 .pfx) and
  `WINDOWS_CERTIFICATE_PASSWORD`. cargo-packager signs the exe, the NSIS
  installer and the MSI with signtool and a DigiCert timestamp. For Azure
  Trusted Signing or an HSM, set `sign-command` under `[windows]` instead.

### Runtime: paths the packaged app depends on

- **Data directory** stays `~/.metaharness` everywhere (`METAHARNESS_DIR`
  overrides): `camp_core::store::default_data_dir` uses `HOME`, then
  `USERPROFILE` on Windows. No package writes there or removes it on
  uninstall.
- **Finding our own binary** (for spawning the MCP subcommand and for MCP
  configs handed to agent CLIs). Use `std::env::current_exe()` for anything
  spawned while the app runs; it resolves to:
  - deb: `/usr/bin/summer-camp`
  - AppImage: `/tmp/.mount_XXXX/usr/bin/summer-camp`, which **disappears
    when the app exits**. Anything written to disk that names the binary
    (an agent's MCP config, a `.cursor/mcp.json`) must use the `APPIMAGE`
    environment variable instead, which the AppImage runtime sets to the
    `.AppImage` file itself; that file accepts the same arguments.
  - macOS: `/Applications/Summer Camp.app/Contents/MacOS/summer-camp`. The
    path has a space: pass it as one argv element, never through a shell
    string.
  - Windows: `…\Summer Camp\summer-camp.exe`, under `%LOCALAPPDATA%` for
    the per-user NSIS installer and `C:\Program Files` for the MSI. The user
    can pick another directory in either, so never hard-code it.

  Suggested helper for camp-harness/camp-mcp:

  ```rust
  /// Path to give anything that will run this binary after we exit.
  pub fn persistent_exe() -> std::io::Result<std::path::PathBuf> {
      if let Some(appimage) = std::env::var_os("APPIMAGE") {
          return Ok(appimage.into());
      }
      std::env::current_exe()?.canonicalize()
  }
  ```

  Verified on Linux by launching the packaged AppImage: `/proc/<pid>/exe` was
  `/tmp/.mount_summer…/usr/bin/summer-camp` and `APPIMAGE` held the file path.
- **Child environment.** The AppRun that cargo-packager/linuxdeploy ship
  exports `PYTHONHOME`, `PYTHONPATH`, `PERLLIB`, `QT_PLUGIN_PATH`,
  `GSETTINGS_SCHEMA_DIR`, `LD_LIBRARY_PATH` and a `PATH`/`XDG_DATA_DIRS`
  prefix pointing into the mount. Agent CLIs inherit the app's environment,
  and `PYTHONHOME` alone breaks every Python an agent starts. So
  `repack-appimage.sh` replaces it with `packaging/linux/AppRun`, a two-line
  script that only execs the binary; bundled libraries are found through the
  binary's `RUNPATH` (`$ORIGIN/../lib`). Verified: the packaged app's
  environment has none of those variables.
- **`xattr` patch on other OSes.** `zed-async-tar` depends on `xattr` only
  under `cfg(unix)`, so the patched crate is never compiled on Windows. Its
  `enoattr` shim uses `libc::ENODATA` on Linux/Android and `libc::ENOATTR`
  elsewhere; libc defines `ENOATTR` for macOS and the BSDs, so macOS builds
  get the original behaviour. CI's macOS job compiles it.

### Gaps

- **Flatpak** is a manifest only. Agent CLIs live on the host, so the
  harness would have to launch them with `flatpak-spawn --host` and give them
  a `flatpak run --command=summer-camp …` MCP command. Not in CI until then.
- **Linux arm64 and Windows arm64** are not built. Both are a matrix entry
  away for cargo-packager; GPUI supports them.
- No auto-update. cargo-packager has an updater crate, if wanted later.
- `cargo fmt --check` runs but does not fail CI: the tree is not
  rustfmt-clean and there is no `rustfmt.toml` yet.

## Order of work

1. Core session and archive ports are recovered; maintain TypeScript data compatibility.
2. Component library + screenshot-diff harness, then screens one at a time:
   library, course map, lesson player and exercises, results, settings, build.
3. Agent harness in Rust (drivers for Claude Code, Codex, Cursor, Gemini) and
   the authoring MCP server, with leaner lesson prompts: send the target
   lesson's blueprint and its prerequisites' summaries, not the whole outline,
   and keep the stable prefix byte-identical so CLI prompt caching applies.
4. Main chat as the home screen; courses become one thing it can open.
5. Declarative widget spec: agents emit a typed tree of design-system
   components plus a sandboxed script for behaviour, rendered natively, so
   generated demos match the design language by construction.
6. Voice: local speech-to-text and text-to-speech, and an optional local LLM
   for live tutoring and interactive lectures. Without the LLM, voice still
   works over the agent-CLI path at higher latency.
7. Learner knowledge graph (local SQLite) and a fixed shipped set of sound
   effects. (Packaging for each platform is in place; see Packaging.)

## Verifying the native app

- `cargo test --workspace` covers core, engine (fake-CLI interview,
  authoring and streamed replies; provenance; outline saving; the smoke
  fixture), harness, voice, widgets, graph and UI logic (markdown parsing,
  word-bank shuffle checked against the JS, course map geometry).
- `tools/smoke-pages.sh` opens screens of a debug build on a private Xvfb
  display and fails on any panic or logged error: every top-level screen
  against a copy of `~/.metaharness`, then `tools/smoke-data` (a lesson with
  every exercise type, a course awaiting review) for each exercise, the
  outline editor, sources, results, the source viewer and the tutor dock.
  `CAMP_START_PAGE` selects the screen: `home`, `library`, `build`,
  `transfer`, `profile`, `settings`, `course`, `course:<id>`,
  `sources:<id>`, `lesson`, `exercise:<n>`, `results`, `quiz-results`,
  `provenance`, `docks`, `tutor`, `tutor:empty`, `build:tray`, and
  `exercise:<n>:pick=<option>`, which answers a choice exercise and checks it. `CAMP_SCROLL=<px>` scrolls the page after launch, for
  the scroll-linked effects. `RUST_LOG=info` turns on logging.
- Screenshots do not work under Xvfb (lavapipe presents black frames), so
  `tools/parity.sh OUT [name ...]` runs the release build on headless sway
  and captures it with grim, captures the web app with headless Chromium on
  the same fixture, and writes `.side.png` and `.diff.png` for each screen
  with the share of pixels that differ. Chromium runs with
  `--font-render-hinting=none`: its default full hinting on Linux rounds
  every glyph advance to a whole pixel, which sets text up to 6% wider than
  Chrome on macOS or Windows (or GPUI) does. On 2026-11-30 every screen was
  under 1.1% different, most exercises under 0.25%.

## Remaining differences from the web app

- Three differences are left on purpose, because they are web bugs rather
  than design. `--plank-shadow` is declared on `:root`, so it captures the
  root `--ledge` once: the verdict, setup card, node panel and others that
  set their own `--ledge` all show the default cream ledge in the web.
  Native draws the coloured ledge the CSS asks for. The outline editor's lesson row is wider than the course
  column at 1440px, so the web draws it under the rail. Settings' install
  hints use a bare `<code>`, which Chrome sets in the system `monospace`
  (a different face per OS, and taller line boxes) where native uses Plex
  Mono.
- Animations: the suggestion row drifts, the tray slides, buttons sink on
  hover, and the course page's head fades, its rail sticks and its unit signs
  stick and fade, all tied to the scroll through `camp_ui::scroll`. The docks
  slide in, the verdict rises and the composer drops into the chat. Not yet:
  the player's own padding easing as a dock opens, and the docks' exit (the
  web has none either; it unmounts them).
- The source viewer shows the archive's text with the quote marked, not
  the archived page itself (the web app's iframe).

## Next steps

1. Run `tools/parity.sh` in CI and fail on a regression. Results can't be
   compared yet (native uses a canned score), and Home is native-only.
2. Manual testing of voice on each platform; connect voice to the player.

Voice and sound share cpal 0.18.2 so Cargo can link one ALSA implementation.
Voice's `device` feature can be disabled for device-free use, but real
microphone and speaker behaviour still needs manual testing on each platform.
