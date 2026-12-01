// Renders one still per beat of the story into out/qa/ for review.
import {bundle} from '@remotion/bundler';
import {openBrowser, renderStill, selectComposition} from '@remotion/renderer';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {webpackOverride} from '../webpack-override.mjs';
const story = JSON.parse(readFileSync('src/story.json', 'utf8'));
const serveUrl = await bundle({entryPoint: 'src/index.tsx', webpackOverride});
const browser = await openBrowser('chrome', process.env.CHROME ? {browserExecutable: process.env.CHROME} : {});
const composition = await selectComposition({serveUrl, id: 'SummerCamp', puppeteerInstance: browser});
mkdirSync('out/qa', {recursive: true});
const frames = [
  {name: 'launch', frame: 30}, {name: 'opening', frame: 60}, {name: 'typing', frame: 130},
  {name: 'thinking', frame: 190}, {name: 'setup', frame: 222}, {name: 'path', frame: 270}, {name: 'panel', frame: 306},
  {name: 'notes', frame: 380}, {name: 'cited', frame: 402}, {name: 'source', frame: 456}, {name: 'ask', frame: 528},
  {name: 'asking', frame: 580}, {name: 'tutor', frame: 700}, {name: 'choose', frame: 806}, {name: 'correct', frame: 834},
  {name: 'wrong', frame: 921}, {name: 'results', frame: 1076},
  {name: 'agents', frame: story.sections.harness + 70}, {name: 'native', frame: story.sections.rust + 80}, {name: 'close', frame: story.sections.end + 50},
];
for (const {name, frame} of frames) {
  await renderStill({serveUrl, composition, frame, output: `out/qa/${name}.png`, puppeteerInstance: browser});
  console.log(name, frame);
}
writeFileSync('out/qa/frames.json', JSON.stringify(frames, null, 2));
await browser.close({silent: true});
