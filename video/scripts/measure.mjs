// Finds where each click target sits in the rendered app and writes
// src/targets.json, which the pointer and camera aim at. Run again after any
// layout change in the scenes or the app's stylesheet.
import {bundle} from '@remotion/bundler';
import {openBrowser, renderStill, selectComposition} from '@remotion/renderer';
import {readFileSync, writeFileSync} from 'node:fs';
import {webpackOverride} from '../webpack-override.mjs';
const story = JSON.parse(readFileSync('src/story.json', 'utf8'));
const serveUrl = await bundle({entryPoint: 'src/index.tsx', webpackOverride});
const browser = await openBrowser('chrome', process.env.CHROME ? {browserExecutable: process.env.CHROME} : {});
// WIDE=1 measures the 1280 × 720 layout the reveal uses, into targets-wide.json.
const wide = Boolean(process.env.WIDE);
const inputProps = {measure: true, wide};
const composition = await selectComposition({serveUrl, id: 'SummerCamp', inputProps, puppeteerInstance: browser});
const frames = [...new Set(Object.values(story.targets).map(t => t.at).filter(Number.isFinite))].sort((a, b) => a - b);
const found = {};
for (const frame of frames) {
  await renderStill({serveUrl, composition, frame, inputProps, output: `${process.env.TMPDIR ?? '/tmp'}/measure-${frame}.png`, puppeteerInstance: browser,
    onBrowserLog: log => { if (log.text.startsWith('MEASURE ')) Object.assign(found, JSON.parse(log.text.slice(8))); }});
}
await browser.close({silent: true});
const missing = Object.entries(story.targets).filter(([name, t]) => t.sel && !found[name]).map(([name]) => name);
for (const r of Object.values(found)) for (const k of Object.keys(r)) r[k] = Math.round(r[k] * 10) / 10;
writeFileSync(wide ? 'src/targets-wide.json' : 'src/targets.json', JSON.stringify(found, null, 2) + '\n');
console.log(found);
if (missing.length) { console.error('Not found:', missing.join(', ')); process.exitCode = 1; }
