# Rust rewrite

Summer Camp is being rebuilt as a native Rust app on [GPUI](https://www.gpui.rs/)
for Linux, Windows and macOS. The TypeScript packages stay in place and keep
working until each piece has a Rust replacement; both read and write the same
data directory (`~/.metaharness`) in the meantime.

## Crates

| Crate | Replaces | State |
| --- | --- | --- |
| `crates/camp-core` | `packages/core` schema, grading, srs, progress, store | Ported. `session.ts` (quiz/lesson sessions) and `archive.ts` (quote location, provenance) not yet. |
| `crates/camp-theme` | the `:root` tokens in `packages/ui/src/styles/app.css` | Ported. Component-level values are ported with each component. |
| `crates/camp-app` | `packages/ui` | Shell only: sidebar ported, main pane is a placeholder course list. |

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
- Parity is checked by screenshot, not by eye. Planned: render each screen in
  both builds at a fixed window size and diff the images in CI.

## Known gaps and workarounds

- **Fonts.** GPUI's Linux text stack ignores a variable font's weight axis, so
  `crates/camp-app/assets/fonts` holds static 400/500/600/700 instances of
  Instrument Sans cut from the web app's variable file (fontTools
  `varLib.instancer`). IBM Plex Sans and Plex Mono are named in the stylesheet
  but bundled in neither build, so body text currently falls back to a system
  font that differs per machine. Bundle Plex (OFL) in both to get parity.
- **Zero-blur shadows.** GPUI's shadow shader paints nothing at blur 0; CSS
  draws a hard edge. `style::shadow` substitutes a 0.05px blur.
- **`xattr` patch.** gpui 0.2.2 pulls `xattr 0.2.3`, which reads
  `libc::ENOATTR` on Linux; current libc only has `ENODATA` there.
  `patches/xattr` is that crate with the one constant fixed, wired in through
  `[patch.crates-io]`. Remove it when gpui drops the dependency.
- **Icons.** `Icons.tsx` is not ported yet; nav items render without them.

## Order of work

1. Finish `camp-core`: sessions/quizzes, source archives and quote location.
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
7. Learner knowledge graph (local SQLite), a fixed shipped set of sound
   effects, and packaging for each platform.
