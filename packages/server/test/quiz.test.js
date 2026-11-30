import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Store } from "@metaharness/core";
import { createApp } from "../dist/index.js";
import { ferrofluidCourse } from "../dist/seed.js";

async function bootApp() {
  const dir = await mkdtemp(join(tmpdir(), "metaharness-quiz-"));
  const store = new Store(dir);
  await store.init();
  const course = await store.saveCourse(ferrofluidCourse());
  const app = createApp({ store, port: 0, host: "127.0.0.1" });
  const { port } = await app.listen();
  const base = `http://127.0.0.1:${port}`;
  const call = async (method, path, body) => {
    const res = await fetch(base + path, {
      method,
      headers: { "content-type": "application/json", origin: base },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
    const text = await res.text();
    return { status: res.status, body: text ? JSON.parse(text) : undefined };
  };
  return { store, course, builder: app.builder, call, async cleanup() { await app.close(); await rm(dir, { recursive: true, force: true }); } };
}

test("quiz scope is enforced and starting it spends no agent compute", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const lesson = ctx.course.units[0].lessons[0];
  const result = await ctx.call("POST", "/api/sessions", {
    courseId: ctx.course.id,
    kind: "quiz",
    quiz: { scope: "lesson", targetId: lesson.id, limit: 5, mode: "standard" },
  });
  assert.equal(result.status, 200);
  assert.equal(result.body.session.kind, "quiz");
  assert.ok(result.body.session.exercises.length <= 5);
  assert.ok(result.body.session.exercises.every((exercise) => lesson.exercises.some((candidate) => candidate.id === exercise.id)));
  assert.equal(ctx.builder.listJobs().length, 0);
});

test("I don't know records a gap and review lapse without hearts, XP, or crowns", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const before = ctx.store.getProgress();
  const started = await ctx.call("POST", "/api/sessions", {
    courseId: ctx.course.id,
    kind: "quiz",
    quiz: { scope: "course", limit: 5, mode: "adaptive" },
  });
  const session = started.body.session;
  const exercise = session.exercises[0];
  const answer = await ctx.call("POST", `/api/sessions/${session.id}/answer`, {
    exerciseId: exercise.id,
    answer: { kind: "dontKnow" },
    note: "I confused this with a neighboring concept.",
  });
  assert.equal(answer.status, 200);
  assert.equal(answer.body.dontKnow, true);
  assert.equal(answer.body.result.correct, false);
  assert.equal(answer.body.hearts, before.hearts);
  assert.ok(ctx.store.getProgress().cards[exercise.id], "the gap should enter spaced repetition");

  // Finish is allowed with unanswered questions; they remain incorrect in the
  // denominator, matching abandoned or skipped quiz questions.
  const completed = await ctx.call("POST", `/api/sessions/${session.id}/complete`, {});
  assert.equal(completed.status, 200);
  assert.equal(completed.body.kind, "quiz");
  assert.equal(completed.body.xpAwarded, 0);
  assert.equal(completed.body.crownEarned, false);
  assert.equal(completed.body.dontKnowCount, 1);
  assert.deepEqual(completed.body.reflectionNotes, ["I confused this with a neighboring concept."]);
  assert.equal(ctx.builder.listJobs().length, 0, "completing a quiz must not trigger lesson authoring");
});
