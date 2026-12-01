// Screenshot a page once it has really rendered, over the DevTools protocol.
//   node tools/web-shot.mjs CHROME URL OUT.png WIDTH HEIGHT [READY_SELECTOR] [EXTRA_MS] [SCRIPT]
// SCRIPT is the body of an async function run in the page once it is ready,
// with `until(selector)` and `sleep(ms)` in scope, for clicking through to a
// state no URL reaches (a lesson in progress).
// Uses Node's built-in WebSocket; no packages needed.
import { spawn } from "node:child_process";
import { writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [chrome, url, out, w, h, ready = "#root > *", extra = "400", script = ""] = process.argv.slice(2);
const profile = mkdtempSync(join(tmpdir(), "web-shot-"));
const proc = spawn(chrome, [
  "--headless", "--no-sandbox", "--hide-scrollbars", "--force-device-scale-factor=1",
  ...(process.env.CHROME_FLAGS ? process.env.CHROME_FLAGS.split(" ") : []),
  `--window-size=${w},${h}`, "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank",
], { stdio: ["ignore", "ignore", "pipe"] });
const cleanup = () => { proc.kill(); rmSync(profile, {recursive:true, force:true}); };
const fail = (msg) => { console.error(msg); cleanup(); process.exit(1); };
setTimeout(() => fail("timed out"), 45000);

const wsUrl = await new Promise((resolve) => {
  let buf = "";
  proc.stderr.on("data", (d) => {
    buf += d;
    const m = buf.match(/DevTools listening on (ws:\/\/\S+)/);
    if (m) resolve(m[1]);
  });
});
const port = new URL(wsUrl).port;
const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find((t) => t.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r));
let id = 0;
const pending = new Map();
ws.addEventListener("message", (e) => {
  const msg = JSON.parse(e.data);
  if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
});
const send = (method, params = {}) =>
  new Promise((resolve) => { const n = ++id; pending.set(n, resolve); ws.send(JSON.stringify({ id: n, method, params })); });

await send("Emulation.setDeviceMetricsOverride", { width: +w, height: +h, deviceScaleFactor: 1, mobile: false });
await send("Page.enable");
await send("Page.navigate", { url });
let rendered = false;
for (let i = 0; i < 200; i++) {
  const r = await send("Runtime.evaluate", {
    expression: `!!document.querySelector(${JSON.stringify(ready)}) && document.fonts.status === "loaded"`,
    returnByValue: true,
  });
  if (r.result?.result?.value) { rendered = true; break; }
  await new Promise((r) => setTimeout(r, 100));
}
if (!rendered) fail(`page never became ready: ${ready}`);
if (script) {
  const body = `(async () => {
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const until = async (sel) => {
      for (let i = 0; i < 100; i++) { const e = document.querySelector(sel); if (e) return e; await sleep(100); }
      throw new Error("never appeared: " + sel);
    };
    ${script}
  })()`;
  const r = await send("Runtime.evaluate", { expression: body, awaitPromise: true });
  if (r.result?.exceptionDetails) fail("script failed: " + JSON.stringify(r.result.exceptionDetails.exception?.description));
}
await new Promise((r) => setTimeout(r, +extra));
const shot = await send("Page.captureScreenshot", { format: "png" });
writeFileSync(out, Buffer.from(shot.result.data, "base64"));
ws.close();
cleanup();
process.exit(0);
