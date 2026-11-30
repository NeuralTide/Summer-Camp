import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { CourseSchema } from "@metaharness/core";

const MCP_ENTRY = fileURLToPath(new URL("../../mcp/dist/standalone.js", import.meta.url));
const initialize = { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-03-26", capabilities: {}, clientInfo: { name: "standalone-test", version: "1.0.0" } } };
const initialized = { jsonrpc: "2.0", method: "notifications/initialized" };

function exchange(courseFile, htmlFile, messages) {
  const input = [...messages, ""].map((message) => typeof message === "string" ? message : JSON.stringify(message)).join("\n");
  const result = spawnSync(process.execPath, [MCP_ENTRY], {
    input,
    encoding: "utf8",
    env: { ...process.env, METAHARNESS_COURSE_FILE: courseFile, METAHARNESS_HTML_FILE: htmlFile },
  });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim().split("\n").filter(Boolean).map(JSON.parse);
}

const response = (messages, id) => {
  const message = messages.find((item) => item.id === id);
  assert.ok(message, `missing MCP response ${id}; got ${messages.map((item) => item.id ?? item.method).join(", ")}`);
  assert.ok(!message.error, message.error?.message);
  return message.result;
};
const textOf = (result) => result.content.map((content) => content.text).join("\n");

test("standalone MCP plans, writes, and exports without the app daemon", async (t) => {
  const dir = await mkdtemp(join(tmpdir(), "mh-standalone-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const courseFile = join(dir, "courses", "light.json");
  const htmlFile = join(dir, "exports", "light.html");

  const planned = exchange(courseFile, htmlFile, [
    initialize,
    initialized,
    { jsonrpc: "2.0", id: 2, method: "tools/list", params: {} },
    { jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "course_plan", arguments: {
      topic: "How light behaves", title: "A Tiny Course on Light", description: "A portable introduction to reflection.", level: "beginner", color: "#d97706",
      units: [{ title: "Reflection", description: "Start with mirrors.", lessons: [{ title: "Bouncing rays", objective: "Explain the law of reflection.", kind: "concept", blueprint: {
        summary: "Connect incident and reflected rays to the surface normal.", keyPoints: ["Angles are measured from the normal", "Incident and reflected angles are equal"], prerequisites: [],
      } }] }], sources: [],
    } } },
  ]);
  assert.deepEqual(response(planned, 2).tools.map((tool) => tool.name).sort(), ["course_export_html", "course_get", "course_plan", "lesson_write"]);
  const lessonId = textOf(response(planned, 3)).match(/lsn_[a-z0-9]+/)?.[0];
  assert.ok(lessonId);

  const authored = exchange(courseFile, htmlFile, [
    initialize,
    initialized,
    { jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "lesson_write", arguments: {
      lessonId,
      blocks: [{ markdown: "A ray reflects at the same angle at which it arrives.", cites: [] }],
      exercises: [
        { type: "true_false", prompt: "Angles are measured from the normal.", answer: true },
        { type: "multiple_choice", prompt: "A ray arrives at 30 degrees. What is its reflection angle?", choices: ["30 degrees", "60 degrees"], answer: "30 degrees" },
        { type: "fill_blank", prompt: "The incoming ray is called the ___ ray.", blanks: [{ accepted: ["incident"] }] },
      ],
    } } },
  ]);
  assert.match(textOf(response(authored, 4)), /Course complete/);
  const exported = exchange(courseFile, htmlFile, [
    initialize,
    initialized,
    { jsonrpc: "2.0", id: 5, method: "tools/call", params: { name: "course_export_html", arguments: { open: false } } },
  ]);
  assert.match(textOf(response(exported, 5)), /Exported/);

  const course = CourseSchema.parse(JSON.parse(await readFile(courseFile, "utf8")));
  assert.equal(course.status, "ready");
  assert.equal(course.units[0].lessons[0].blueprint.keyPoints.length, 2);
  assert.equal(course.units[0].lessons[0].exercises.length, 3);
  const html = await readFile(htmlFile, "utf8");
  assert.match(html, /A Tiny Course on Light/);
  assert.match(html, /A ray reflects at the same angle/);
  assert.match(html, /30 degrees/);
  assert.match(html, /<!doctype html>/);
});
