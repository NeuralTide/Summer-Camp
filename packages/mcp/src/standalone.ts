#!/usr/bin/env node
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { spawn } from "node:child_process";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";
import {
  BuildConfigSchema,
  CoursePlanSchema,
  CourseSchema,
  LessonWriteSchema,
  correctAnswerFor,
  formatZodError,
  prefixedId,
  slugify,
  type Course,
  type Exercise,
} from "@metaharness/core";

const COURSE_FILE = resolve(process.env.METAHARNESS_COURSE_FILE ?? "./course.json");
const HTML_FILE = resolve(process.env.METAHARNESS_HTML_FILE ?? COURSE_FILE.replace(/\.json$/i, "") + ".html");

const server = new McpServer(
  { name: "metaharness-standalone", version: "0.1.0" },
  {
    instructions:
      "Build a portable interactive course without the Summer Camp app. Call course_plan once, then course_get, " +
      "then lesson_write once per lesson. Author lessons one at a time. Finish with course_export_html.",
  },
);

const ok = (text: string) => ({ content: [{ type: "text" as const, text }] });
const fail = (text: string) => ({ content: [{ type: "text" as const, text }], isError: true });
const guard = async (fn: () => Promise<ReturnType<typeof ok>>) => {
  try { return await fn(); } catch (error) { return fail((error as Error).message); }
};

async function loadCourse(): Promise<Course> {
  let raw: unknown;
  try { raw = JSON.parse(await readFile(COURSE_FILE, "utf8")); }
  catch { throw new Error(`No standalone course at ${COURSE_FILE}. Call course_plan first.`); }
  const parsed = CourseSchema.safeParse(raw);
  if (!parsed.success) throw new Error(`Course file is invalid:\n${formatZodError(parsed.error)}`);
  return parsed.data;
}

async function saveCourse(course: Course): Promise<void> {
  const parsed = CourseSchema.safeParse({ ...course, updatedAt: new Date().toISOString() });
  if (!parsed.success) throw new Error(formatZodError(parsed.error));
  await mkdir(dirname(COURSE_FILE), { recursive: true });
  const tmp = `${COURSE_FILE}.${process.pid}.tmp`;
  await writeFile(tmp, `${JSON.stringify(parsed.data, null, 2)}\n`, "utf8");
  await rename(tmp, COURSE_FILE);
}

const blueprint = z.object({
  summary: z.string().min(1),
  keyPoints: z.array(z.string().min(1)).min(2).max(10),
  prerequisites: z.array(z.string().min(1)).max(10).default([]),
});
const planLesson = z.object({
  title: z.string().min(1),
  objective: z.string().min(1),
  kind: z.enum(["concept", "practice", "checkpoint"]).default("concept"),
  blueprint,
});

server.registerTool("course_plan", {
  title: "Plan a standalone course",
  description:
    "Create the complete metadata-first course outline. Every lesson needs a blueprint because later lessons are authored " +
    "in separate calls. This replaces the current standalone course file.",
  inputSchema: {
    topic: z.string().min(2).describe("The learner's requested topic"),
    title: z.string().min(2),
    description: z.string().default(""),
    level: z.enum(["beginner", "intermediate", "advanced"]).default("beginner"),
    color: z.string().regex(/^#[0-9a-fA-F]{6}$/).default("#769826"),
    units: z.array(z.object({ title: z.string(), description: z.string().default(""), lessons: z.array(planLesson).min(1).max(8) })).min(1).max(8),
    sources: z.array(z.object({ title: z.string(), url: z.string().url().optional(), note: z.string().optional() })).default([]),
  },
}, async (input) => guard(async () => {
  const plan = CoursePlanSchema.parse(input);
  const now = new Date().toISOString();
  const config = BuildConfigSchema.parse({
    maxUnits: input.units.length,
    maxLessonsPerUnit: Math.max(...input.units.map((unit) => unit.lessons.length)),
    maxSources: Math.max(8, Math.min(20, input.sources.length)),
  });
  const course: Course = {
    id: prefixedId("crs"), slug: slugify(input.title), title: input.title, topic: input.topic,
    description: input.description, level: input.level, status: "authoring", curation: "manual",
    buildConfig: config, color: input.color, sources: plan.sources, claims: [], researchNotes: "",
    units: input.units.map((unit) => ({
      id: prefixedId("unt", 6), title: unit.title, description: unit.description,
      lessons: unit.lessons.map((lesson) => ({
        id: prefixedId("lsn", 6), title: lesson.title, objective: lesson.objective, kind: lesson.kind,
        blueprint: lesson.blueprint, notes: "", exercises: [], citations: [], authored: false,
      })),
    })),
    createdAt: now, updatedAt: now,
  };
  await saveCourse(course);
  return ok(`Plan saved to ${COURSE_FILE}.\n\n${course.units.flatMap((unit) => unit.lessons.map((lesson) => `${lesson.id}  ${unit.title} › ${lesson.title}`)).join("\n")}`);
}));

server.registerTool("course_get", {
  title: "Read the standalone course",
  description: "Read the outline, blueprints, generated lesson ids, and authoring status.",
  inputSchema: { includeContent: z.boolean().default(false) },
}, async ({ includeContent }) => guard(async () => {
  const course = await loadCourse();
  if (includeContent) return ok(JSON.stringify(course, null, 2));
  return ok(JSON.stringify({ ...course, units: course.units.map((unit) => ({ ...unit, lessons: unit.lessons.map(({ notes: _n, exercises: _e, ...lesson }) => lesson) })) }, null, 2));
}));

server.registerTool("lesson_write", {
  title: "Write one standalone lesson",
  description:
    "Write exactly one planned lesson. Teach from its blueprint, use concise Markdown notes, and include varied exercises. " +
    "Answers reference literal option values, never positions.",
  inputSchema: {
    lessonId: z.string(),
    blocks: LessonWriteSchema.shape.blocks,
    exercises: LessonWriteSchema.shape.exercises,
  },
}, async ({ lessonId, blocks, exercises }) => guard(async () => {
  const course = await loadCourse();
  const exists = course.units.some((unit) => unit.lessons.some((lesson) => lesson.id === lessonId));
  if (!exists) throw new Error(`Unknown lesson id ${lessonId}. Call course_get for valid ids.`);
  if (exercises.length > course.buildConfig.maxExercisesPerLesson) throw new Error(`Maximum ${course.buildConfig.maxExercisesPerLesson} exercises per lesson.`);
  const written = exercises.map((exercise) => ({ ...exercise, id: prefixedId("exr", 8) })) as Exercise[];
  const next: Course = {
    ...course,
    units: course.units.map((unit) => ({ ...unit, lessons: unit.lessons.map((lesson) => lesson.id === lessonId
      ? { ...lesson, notes: blocks.map((block) => block.markdown.trim()).join("\n\n"), exercises: written, citations: [], authored: true }
      : lesson) })),
  };
  const complete = next.units.every((unit) => unit.lessons.every((lesson) => lesson.authored));
  next.status = complete ? "ready" : "authoring";
  await saveCourse(next);
  return ok(`Saved ${written.length} exercises. ${complete ? "Course complete; export it now." : "Call course_get for the next unwritten lesson."}`);
}));

server.registerTool("course_export_html", {
  title: "Export and open the course",
  description: "Render the course as one self-contained HTML file. Optionally open it in the default browser.",
  inputSchema: { open: z.boolean().default(true) },
}, async ({ open }) => guard(async () => {
  const course = await loadCourse();
  await mkdir(dirname(HTML_FILE), { recursive: true });
  await writeFile(HTML_FILE, renderCourse(course), "utf8");
  if (open) {
    const command = process.platform === "darwin" ? "open" : process.platform === "win32" ? "cmd" : "xdg-open";
    const args = process.platform === "win32" ? ["/c", "start", "", HTML_FILE] : [HTML_FILE];
    try { spawn(command, args, { detached: true, stdio: "ignore" }).unref(); } catch { /* file still exported */ }
  }
  return ok(`Exported ${HTML_FILE}${open ? " and asked the browser to open it" : ""}.`);
}));

function esc(value: unknown): string {
  return String(value ?? "").replace(/[&<>"']/g, (char) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[char]!);
}
function prose(markdown: string): string {
  return markdown.split(/\n{2,}/).map((part) => `<p>${esc(part).replace(/\n/g, "<br>")}</p>`).join("");
}
function renderCourse(course: Course): string {
  const units = course.units.map((unit, ui) => `<section><h2>${ui + 1}. ${esc(unit.title)}</h2><p class="muted">${esc(unit.description)}</p>${unit.lessons.map((lesson, li) => `<article><h3>${ui + 1}.${li + 1} ${esc(lesson.title)}</h3><p class="objective">${esc(lesson.objective)}</p>${lesson.authored ? `${prose(lesson.notes)}<h4>Check your understanding</h4>${lesson.exercises.map((exercise) => `<details><summary>${esc(exercise.prompt)}</summary><div class="answer"><strong>Answer:</strong> ${esc(correctAnswerFor(exercise))}${exercise.explanation ? `<p>${esc(exercise.explanation)}</p>` : ""}</div></details>`).join("")}` : `<p class="pending">This lesson is planned but not authored yet.</p>`}</article>`).join("")}</section>`).join("");
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${esc(course.title)}</title><style>:root{color-scheme:light dark;--accent:${esc(course.color)}}*{box-sizing:border-box}body{font:16px/1.65 system-ui,sans-serif;max-width:880px;margin:auto;padding:40px 22px;background:#f7f2e7;color:#272622}header{border-left:8px solid var(--accent);padding-left:20px;margin-bottom:42px}h1{font-size:2.5rem;margin:.1em 0}h2{margin-top:52px;border-bottom:2px solid #d9d1bf;padding-bottom:8px}article{background:#fffdf7;border:1px solid #ddd4c2;border-radius:14px;padding:24px;margin:18px 0;box-shadow:0 3px 0 #d9d1bf}.muted,.objective{color:#68645b}.objective{font-weight:600}details{border-top:1px solid #e4ddcf;padding:12px 0}summary{cursor:pointer;font-weight:600}.answer{margin-top:10px;padding:12px;background:#eef4df;border-radius:8px}.pending{font-style:italic;color:#8b867b}@media(prefers-color-scheme:dark){body{background:#1d1c19;color:#eee9df}article{background:#292722;border-color:#454138;box-shadow:0 3px 0 #111}.muted,.objective{color:#bbb4a7}.answer{background:#344126}h2,details{border-color:#454138}}</style></head><body><header><div>${esc(course.level)}</div><h1>${esc(course.title)}</h1><p>${esc(course.description)}</p></header>${units}</body></html>`;
}

const transport = new StdioServerTransport();
await server.connect(transport);
