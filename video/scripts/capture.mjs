// Screenshot a page once it has really rendered, over the DevTools protocol.
//   node tools/web-shot.mjs CHROME URL OUT.png WIDTH HEIGHT [READY_SELECTOR] [EXTRA_MS]
// Uses Node's built-in WebSocket; no packages needed.
import { spawn } from "node:child_process";
import { writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [chrome, url, out, w, h, ready = "#root > *", extra = "400"] = process.argv.slice(2);
const profile = mkdtempSync(join(tmpdir(), "web-shot-"));
const proc = spawn(chrome, [
  "--headless", "--no-sandbox", "--hide-scrollbars", "--force-device-scale-factor=1",
  `--window-size=${w},${h}`, "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank",
], { stdio: ["ignore", "ignore", "pipe"] });
const fail = (msg) => { console.error(msg); proc.kill(); process.exit(1); };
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

const evaluate = async (expression) => {
 const r = await send("Runtime.evaluate", {expression, returnByValue:true, awaitPromise:true});
 if(r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails));
 return r.result?.result?.value;
};
const wait = ms => new Promise(r=>setTimeout(r,ms));
await send("Page.navigate", {url});
await wait(1800);
// Omit only decorative assets whose redistribution terms are unresolved.
await evaluate(`(() => {const s=document.createElement('style');s.textContent='.node-row__scenery {display:none!important}';document.head.append(s)})()`);
const shot = async name => {
 await wait(450);
 const r=await send("Page.captureScreenshot",{format:"png"});
 writeFileSync(new URL('../public/captures/'+name+'.png',import.meta.url),Buffer.from(r.result.data,'base64'));
};
const click = async selector => {
 const ok=await evaluate(`(() => {const el=document.querySelector(${JSON.stringify(selector)});if(!el)return false;el.click();return true})()`);
 if(!ok)throw new Error('Missing '+selector);
 await wait(650);
};
await shot('path');
await click('.node[data-current="true"]');
await shot('start');
await click('.node-panel__action');
await shot('notes');
await evaluate(`Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='Next')?.click()`);
await wait(600);
await shot('question');
await evaluate(`Array.from(document.querySelectorAll('button')).find(b=>b.textContent.includes('Orange'))?.click()`);
await shot('selected');
await evaluate(`Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='Check')?.click()`);
await shot('correct');
console.log(await evaluate('document.body.innerText'));
ws.close();proc.kill();process.exit(0);
