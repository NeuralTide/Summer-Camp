# Summer Camp

An open-source course generator that runs on the coding agent you already have.

Ask it about anything — Bayesian statistics, the French Revolution, how compilers
work — and it interviews you for a minute, then builds a full course: units,
lessons, notes, and exercises you actually answer, on a path you work down with
XP, hearts, streaks and spaced repetition.

Each course also has an on-demand Quiz mode. Choose a lesson, unit, or the
whole course and take a standard mix or an adaptive set weighted toward weak
and unseen material. Quizzes reuse authored exercises, so they require no new
agent run; “I don't know” is tracked as a knowledge gap and feeds review
scheduling without costing hearts or changing course progression.

**It has no API key.** Summer Camp never talks to a model provider. It drives
whichever agent CLI is installed on your machine — Claude Code, Codex, Cursor,
or Gemini — through an MCP toolset, so course generation is spent from the
subscription you already pay for and nothing is metered by this project.

---

## Why it's built this way

Every other AI course generator is a hosted service holding its own API key,
which is why they all charge per seat. Pointing an agent CLI at the problem
instead makes the marginal cost of a course zero to whoever runs it, and means
your courses are plain JSON files on your own disk rather than rows in someone
else's database.

The harness layer is deliberately generic. Adding a driver is one file — see
`packages/harness/src/drivers/` — and the app degrades gracefully to whatever a
given CLI can do, rather than requiring a specific vendor.

## Install

The web app below is the current release. A native desktop app (Rust/GPUI,
see [docs/rust-rewrite.md](docs/rust-rewrite.md)) is being built alongside it
and ships as installers on the
[Releases page](https://github.com/NeuralTide/Summer-Camp/releases). It is an
early preview: it reads the same `~/.metaharness` courses and supports native
course generation, lessons, quizzes, and progress. Cross-platform installer and
real-device voice verification are still pending.

| Platform | Download | Notes |
| --- | --- | --- |
| Linux (x86_64) | `summer-camp_<version>_x86_64.AppImage` | `chmod +x` it and run. Works on any distro with glibc 2.35+ and a Vulkan driver. |
| Debian / Ubuntu | `summer-camp_<version>_amd64.deb` | `sudo apt install ./summer-camp_<version>_amd64.deb` |
| Windows 10/11 (x64) | `Summer Camp_<version>_x64-setup.exe` or `.msi` | The setup.exe installs for your user only, without admin rights. Unsigned builds trigger SmartScreen: choose *More info → Run anyway*. |
| macOS 10.15.7+ (Apple Silicon and Intel) | `Summer Camp_<version>_universal.dmg` | Drag *Summer Camp* to Applications. If the build is not notarized, macOS blocks the first launch; open *System Settings → Privacy & Security* and choose *Open Anyway*. |

`SHA256SUMS.txt` on each release lists the checksums. Whichever you
install, you still need one of the agent CLIs below. To build the installers
yourself, see [Packaging](docs/rust-rewrite.md#packaging).

## Requirements

- **Node 20+**
- **At least one agent CLI**, installed and authenticated:

  | CLI | Authoring | Notes |
  | --- | --- | --- |
  | [Claude Code](https://claude.com/claude-code) | yes | the only one with a first-party web-search tool for the research pass |
  | [Codex](https://github.com/openai/codex) | yes | needs a build with `exec` and MCP support |
  | Cursor CLI | yes | reads MCP servers from `.cursor/mcp.json` |
  | Gemini CLI | yes | reads MCP servers from `.gemini/settings.json` |

  Models and reasoning effort are detected from the installed binary where it
  advertises them, so the picker follows your CLI rather than a list baked in
  here.

## Quickstart

```bash
npm install
npm run build
npm start          # serves the app and opens it
```

Then describe what you want to learn. The agent asks a couple of questions and
creates the complete course outline, including a blueprint for every future
lesson. It writes the first lesson in its own agent pass, then continues one
lesson at a time as you progress. This keeps waits and context usage bounded.

Data lives in `~/.metaharness` — one JSON file per course, plus your progress.
Complete courses can be exported and imported as portable `.course.json` files
from the Import / Export page in the main navigation. Importing always creates a
new course; local progress IDs and source citations are not copied.

## Standalone MCP

You can also use the course builder without starting the Summer Camp app. The
standalone MCP stores one course as JSON, authors one lesson per tool call, and
exports a self-contained HTML reader that works without a server.

Build the project, choose output paths, and register the MCP with your coding
agent. Replace `/absolute/path/to/Summer-Camp` and the output paths below.

For Codex:

```bash
codex mcp add summer-camp-course \
  --env METAHARNESS_COURSE_FILE=/absolute/path/to/my-course.json \
  --env METAHARNESS_HTML_FILE=/absolute/path/to/my-course.html \
  -- node /absolute/path/to/Summer-Camp/packages/mcp/dist/standalone.js
```

For Claude Code:

```bash
claude mcp add --scope user summer-camp-course \
  -e METAHARNESS_COURSE_FILE=/absolute/path/to/my-course.json \
  -e METAHARNESS_HTML_FILE=/absolute/path/to/my-course.html \
  -- node /absolute/path/to/Summer-Camp/packages/mcp/dist/standalone.js
```

Then ask the agent:

> Build me a beginner course on color theory. Plan every lesson with a
> blueprint first, write the lessons one at a time, then export and open the
> HTML course.

The four tools are `course_plan`, `course_get`, `lesson_write`, and
`course_export_html`. The export tool opens the finished page by default; pass
`open: false` when running headlessly. If the output environment variables are
omitted, the MCP writes `course.json` and `course.html` in its working directory.

## Layout

| Package | What it holds |
| --- | --- |
| `core` | course/exercise schema, SM-2 scheduling, deterministic grading, progress and gamification rules, JSON persistence |
| `harness` | driver layer over the agent CLIs, with capability detection read off each binary |
| `mcp` | the authoring toolset the agent calls to plan a course and write lessons |
| `server` | build pipeline, HTTP API, SSE event bus, tamper-resistant session and grading endpoints |
| `ui` | React app — the lesson path, the player, the build interview |

Grading is local and deterministic for every exercise type except short answers,
so the player never blocks on a model. Short answers get an instant heuristic
verdict and an optional model second opinion in the background.

The server holds session state rather than trusting the browser: the client only
ever says "here is my answer to exercise X", and the server decides what that
means for your score, hearts and XP.

```bash
npm test          # server + core test suite
npm run typecheck
npm run dev       # server with reload
npm run dev:ui    # Vite dev server for the UI
```

## Courses are AI-generated

Read them that way. The agent writes confidently and is sometimes wrong — in
testing, a lesson on attention asserted that self-attention is bidirectional,
which is true of BERT and false of the decoder-only models the course was
actually about.

Nothing here has been reviewed by a subject expert. If you show a generated
course to anyone else, tell them where it came from.

## Licensing

Code is MIT — see [LICENSE](LICENSE).

Bundled assets are **not** all under that licence, and anyone forking this
should know which is which:

| Asset | Licence |
| --- | --- |
| Instrument Sans (`packages/ui/src/fonts/`) | SIL Open Font License 1.1 — see `InstrumentSans-OFL.txt` beside it |
| IBM Plex Sans / Mono | SIL Open Font License 1.1, via `@fontsource` |
| KaTeX fonts | MIT, via `katex` |
| App icon (`packaging/icons/`) | MIT, drawn for this project |
| Scenery art (`packages/ui/src/assets/scenery/*.svg`) | **generated with Higgsfield; redistribution terms unresolved** |

That last row is a genuine open question, not boilerplate. Resolve it or replace
those five files before publishing a fork.

## Status

Early. The generator works and the app around it is complete enough to use
daily, but it has not been run by anyone but its author. Treat the first public
release as a preview and report rough edges through the issue tracker.
