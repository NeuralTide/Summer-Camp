# Summer Camp · Remotion walkthrough

A 49-second, 1920×1080, 30 fps story edit: click the icon, the window springs
open, type a course prompt, build it, open the first lesson, check a cited
paragraph against its source, ask the tutor a question, answer three questions
(one missed), finish the lesson. Two closing beats follow: the agents Summer
Camp can drive (the built-in drivers in `crates/camp-harness`, plus its custom
command), and what the desktop app is built on (Rust, GPUI, Vulkan / Metal /
DirectX 11; no browser, Electron or Node). No performance figures are shown:
none have been measured in a way worth quoting.

## How it is made

Nothing in the window is a screenshot. Every frame renders the web app's own
UI live: `packages/ui/src/styles/app.css`, its icons, its `Shell` sidebar and
its `FieldPath` lesson path are imported straight from `packages/ui`. The
screens whose real components hold their own state (the Create chat, the
lesson player, the results screen) are restated in `src/scenes/` with the same
markup and class names, driven by the frame number instead of input.

- The app is laid out at its real size (960 × 560, zoomed 1.5× as the app zooms
  `<body>`), so text stays sharp when the camera pushes in.
- The app's CSS animations are paused and seeked to the frame
  (`src/app-viewport.css`); its `:hover` and `:active` rules are copied onto
  `[data-hover]` / `[data-press]` so the pointer presses buttons with the app's
  real pressed states (`src/frame.ts`).
- `src/story.json` is the whole timeline: scene starts, typing, clicks, camera
  keyframes, and the click targets. `src/targets.json` holds where each target
  sits, measured from the rendered app by `npm run measure`.
- The citation is real: the quote is verbatim from the Wikipedia article
  *Fraunhofer lines* (CC BY-SA 4.0, archived in `demo-data/sources/`), and its
  badge comes from running the app's own `gradeSupport` / `locateQuote`
  (`packages/core`) over the lesson paragraph — `node scripts/grade-citation.mjs`.
- The interview reply, the tutor's answer and the setup card are scripted for the edit, not a
  recorded agent run. Course content is the synthetic astronomy course in
  `demo-data/courses/astronomy.json`. Build waits are omitted.

## Preview and export

```sh
cd video
npm install
npm run studio      # select SummerCamp
npm run typecheck
npm run measure     # after any layout change: re-aims pointer and camera
npm run audio       # sound cues follow src/story.json
npm run render
npm run qa          # review stills in out/qa/
```

If Remotion cannot find Chrome, set `CHROME=/path/to/chrome` for the node
scripts and append `-- --browser-executable=/path/to/chrome` to render/poster.
`remotion.config.ts` aliases React so `packages/ui` shares Remotion's React 19.

Sound effects were generated with ElevenLabs (sound effects v3). All takes
are kept in `sfx/takes/`; `scripts/prep-sfx.py` trims and levels the chosen
ones into `sfx/*.wav`, and `scripts/make-audio.py` places each on its frame
from `src/story.json`, over a quiet synthesized pulse. The video also works
muted.

## Direction borrowed from Narrows

One persistent object carries the edit: the app window. The cursor motivates
transitions. Camera pushes follow the current task and settle while text is
read. Sounds attach to actions. The screen demonstrates actual behavior.

The visual language is Summer Camp's: cream, olive, lime, sun, and ember;
Instrument Sans; playful, tactile UI; and a white canvas.
There is no Narrows topology, gold discovery language, or copied shot sequence.

## Asset rights and provenance

- App icon and application UI: this repository, MIT.
- Instrument Sans: SIL OFL; license bundled in `public/InstrumentSans-OFL.txt`.
- UI fonts IBM Plex: SIL OFL, already bundled by the application.
- Wallpaper: original SVG paths in the composition.
- Audio: original deterministic synthesis, no recordings or paid media.
- The path scenery with unresolved redistribution rights is hidden in the video.
- Course content is AI-generated synthetic demo material, not reviewed teaching content.

