# Native Rust implementation checklist

The TypeScript application is the behaviour reference. Native controls must
perform their advertised actions; placeholder screens do not count as complete.

- [x] Engine: course lifecycle, settings, sessions, grading, progress and results
- [x] Portable course/lesson import and export with new local identifiers
- [x] Native agent authoring: MCP, planning, incremental lessons, cancellation/retry
- [x] Build interview, outline editing and review approval
- [x] Library, course map, lesson player (all nine exercise types), results
- [x] Settings, profile, import/export and usable home tutor
- [x] Lesson tutor, correction reports, sources and citation inspection
- [x] Rich text, math, course nodes and feedback effects
- [x] Connect graph, sound, voice and declarative widget/lecture playback (voice untested on real devices)
- [ ] Integration tests (done), native interaction verification (smoke renders only; no screenshots or clicks) and packaging checks

Existing data stays in the shared ~/.metaharness directory. Keep Claude's
worktrees intact until their useful work is integrated and verified.
