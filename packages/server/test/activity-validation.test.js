import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Store } from "@metaharness/core";
import { createApp } from "../dist/index.js";
import { ferrofluidCourse } from "../dist/seed.js";

async function bootApp() {
  const dir = await mkdtemp(join(tmpdir(), "metaharness-activities-"));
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
    return { status: res.status, body: JSON.parse(await res.text()) };
  };
  return { store, course, call, async cleanup() { await app.close(); await rm(dir, { recursive: true, force: true }); } };
}

function findExercise(course, type) {
  for (const unit of course.units) for (const lesson of unit.lessons) {
    const exercise = lesson.exercises.find((candidate) => candidate.type === type);
    if (exercise) return { lesson, exercise };
  }
  throw new Error(`seed has no ${type}`);
}

test("an incomplete typed answer is retryable and consumes no progress", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const { lesson, exercise } = findExercise(ctx.course, "short_answer");
  const started = await ctx.call("POST", "/api/sessions", { courseId: ctx.course.id, lessonId: lesson.id, kind: "lesson" });
  const before = ctx.store.getProgress().hearts;
  const response = await ctx.call("POST", `/api/sessions/${started.body.session.id}/answer`, {
    exerciseId: exercise.id,
    answer: { kind: "text", value: "Too short" },
  });
  assert.equal(response.status, 200);
  assert.equal(response.body.retryable, true);
  assert.equal(response.body.hearts, before);
  assert.equal(ctx.store.getProgress().cards[exercise.id], undefined);
});

test("partial matching is retryable and cannot create an SRS failure", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const { lesson, exercise } = findExercise(ctx.course, "match_pairs");
  const started = await ctx.call("POST", "/api/sessions", { courseId: ctx.course.id, lessonId: lesson.id, kind: "lesson" });
  const pair = exercise.pairs[0];
  const response = await ctx.call("POST", `/api/sessions/${started.body.session.id}/answer`, {
    exerciseId: exercise.id,
    answer: { kind: "pairs", values: [pair] },
  });
  assert.equal(response.status, 200);
  assert.equal(response.body.retryable, true);
  assert.match(response.body.result.feedback, /every tile/i);
  assert.equal(ctx.store.getProgress().cards[exercise.id], undefined);
});
