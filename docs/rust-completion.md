# Native Rust implementation checklist

The TypeScript application is the behaviour reference. Native controls must
perform their advertised actions; placeholder screens do not count as complete.

- [x] Engine: course lifecycle, settings, sessions, grading, progress and results
- [x] Portable course/lesson import and export with new local identifiers
- [x] Native agent authoring: MCP, planning, incremental lessons, cancellation/retry
- [ ] Build interview (done), outline editing and review approval (working, not restyled)
- [ ] Library, course map, lesson player shell (done); nine exercise inputs and results (working, not restyled)
- [ ] Settings, profile, import/export (done); home tutor (working, not restyled)
- [ ] Lesson tutor, correction reports, sources and citation inspection
- [ ] Rich text, math and course path map (done); feedback effects
- [ ] Connect graph, sound, voice and declarative widget/lecture playback
- [ ] Integration tests, native interaction verification and packaging checks

Existing data stays in the shared ~/.metaharness directory. Keep Claude's
worktrees intact until their useful work is integrated and verified.
