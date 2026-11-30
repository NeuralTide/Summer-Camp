import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Store } from "@metaharness/core";
import { createApp } from "../dist/index.js";
import { ferrofluidCourse } from "../dist/seed.js";

async function bootApp() {
  const dir = await mkdtemp(join(tmpdir(), "metaharness-transfer-"));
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
  return { store, course, call, async cleanup() { await app.close(); await rm(dir, { recursive: true, force: true }); } };
}

test("a lesson round-trip regenerates local ids and drops citations", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const original = ctx.course.units[0].lessons[0];

  const exported = await ctx.call("GET", `/api/courses/${ctx.course.id}/lessons/${original.id}/export`);
  assert.equal(exported.status, 200);
  assert.equal(exported.body.format, "metaharness.lesson");
  assert.equal(exported.body.version, 1);

  const imported = await ctx.call("POST", `/api/courses/${ctx.course.id}/lessons/import`, { bundle: exported.body });
  assert.equal(imported.status, 200);
  assert.notEqual(imported.body.lessonId, original.id);

  const stored = ctx.store.getCourse(ctx.course.id);
  const copy = stored.units.flatMap((unit) => unit.lessons).find((lesson) => lesson.id === imported.body.lessonId);
  assert.ok(copy);
  assert.equal(copy.title, original.title);
  assert.deepEqual(copy.citations, []);
  assert.equal(copy.authored, true);
  assert.equal(copy.exercises.length, original.exercises.length);
  assert.ok(copy.exercises.every((exercise, i) => exercise.id !== original.exercises[i].id));
});

test("malformed lesson files are rejected without changing the course", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const before = ctx.store.getCourse(ctx.course.id).units.flatMap((unit) => unit.lessons).length;
  const result = await ctx.call("POST", `/api/courses/${ctx.course.id}/lessons/import`, {
    bundle: { format: "metaharness.lesson", version: 99, lesson: {} },
  });
  assert.equal(result.status, 400);
  assert.equal(ctx.store.getCourse(ctx.course.id).units.flatMap((unit) => unit.lessons).length, before);
});

test("a whole-course round-trip creates a separate course with fresh ids", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());

  const exported = await ctx.call("GET", `/api/courses/${ctx.course.id}/export`);
  assert.equal(exported.status, 200);
  assert.equal(exported.body.format, "metaharness.course");
  assert.equal(exported.body.version, 1);

  const imported = await ctx.call("POST", "/api/courses/import", { bundle: exported.body });
  assert.equal(imported.status, 200);
  assert.notEqual(imported.body.course.id, ctx.course.id);

  const copy = ctx.store.getCourse(imported.body.course.id);
  assert.ok(copy);
  assert.equal(copy.title, ctx.course.title);
  assert.notEqual(copy.units[0].id, ctx.course.units[0].id);
  assert.notEqual(copy.units[0].lessons[0].id, ctx.course.units[0].lessons[0].id);
  assert.notEqual(copy.units[0].lessons[0].exercises[0].id, ctx.course.units[0].lessons[0].exercises[0].id);
  assert.deepEqual(copy.claims, []);
  assert.ok(copy.units.flatMap((unit) => unit.lessons).every((lesson) => lesson.citations.length === 0));
});

test("malformed course files are rejected without creating a course", async (t) => {
  const ctx = await bootApp();
  t.after(() => ctx.cleanup());
  const before = ctx.store.listCourses().length;
  const result = await ctx.call("POST", "/api/courses/import", {
    bundle: { format: "metaharness.course", version: 99, course: {} },
  });
  assert.equal(result.status, 400);
  assert.equal(ctx.store.listCourses().length, before);
});
