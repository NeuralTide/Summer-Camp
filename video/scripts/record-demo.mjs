// Captures the running app, with real pointer/key events and real agent responses.
import {spawn} from 'node:child_process';
import {writeFileSync,readFileSync,mkdirSync,mkdtempSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
const CHROME=process.env.CHROME || '/home/andrew/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell';
const base=process.env.DEMO_URL || 'http://127.0.0.1:5291';
const dir=new URL('../public/demo/',import.meta.url);mkdirSync(dir,{recursive:true});
const proc=spawn(CHROME,['--headless','--no-sandbox','--hide-scrollbars','--force-device-scale-factor=1','--remote-debugging-port=0',`--user-data-dir=${mkdtempSync(join(tmpdir(),'camp-video-'))}`,'about:blank'],{stdio:['ignore','ignore','pipe']});
const endpoint=await new Promise(resolve=>{let b='';proc.stderr.on('data',d=>{b+=d;const m=b.match(/DevTools listening on (ws:\/\/\S+)/);if(m)resolve(m[1])})});
const targets=await(await fetch(`http://127.0.0.1:${new URL(endpoint).port}/json/list`)).json();
const ws=new WebSocket(targets.find(t=>t.type==='page').webSocketDebuggerUrl);await new Promise(r=>ws.addEventListener('open',r));
let id=0;const pending=new Map();ws.addEventListener('message',e=>{const m=JSON.parse(e.data);if(m.id){pending.get(m.id)?.(m);pending.delete(m.id)}});
const send=(method,params={})=>new Promise((r,reject)=>{const n=++id;pending.set(n,m=>m.error?reject(new Error(JSON.stringify(m.error))):r(m.result));ws.send(JSON.stringify({id:n,method,params}))});
const ev=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw new Error(JSON.stringify(r.exceptionDetails));return r.result?.value};
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
let pointer={x:1180,y:680};const segments=process.env.RESUME?JSON.parse(readFileSync(new URL('../src/demo.json',import.meta.url))).filter(s=>['launch','prompt','reply','setup','building'].includes(s.name)):[];let current;
async function snap(){const t=Date.now();const r=await send('Page.captureScreenshot',{format:'jpeg',quality:94});const name=`${current.name}-${String(current.frames.length).padStart(4,'0')}.jpg`;writeFileSync(new URL(name,dir),Buffer.from(r.data,'base64'));current.frames.push({file:name,cursor:{...pointer}});await sleep(Math.max(0,83-(Date.now()-t)))}
async function hold(n){for(let i=0;i<n;i++)await snap()}
async function segment(name,fn){current={name,frames:[]};segments.push(current);console.log('Recording',name);await fn();writeFileSync(new URL('../src/demo.json',import.meta.url),JSON.stringify(segments));}
async function box(selector){return ev(`(()=>{const e=document.querySelector(${JSON.stringify(selector)});if(!e)return null;const r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()`)}
async function move(p,n=10){const a={...pointer};for(let i=1;i<=n;i++){const t=i/n;const s=t*t*(3-2*t);pointer={x:a.x+(p.x-a.x)*s,y:a.y+(p.y-a.y)*s};await send('Input.dispatchMouseEvent',{type:'mouseMoved',...pointer});await snap()}}
async function click(selector){await ev(`document.querySelector(${JSON.stringify(selector)})?.scrollIntoView({behavior:'smooth',block:'center'})`);await hold(10);const p=await box(selector);if(!p)throw new Error('Missing '+selector);await move(p);await send('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',clickCount:1,...pointer});await snap();await send('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',clickCount:1,...pointer});await hold(8)}
async function textButton(text){return ev(`(()=>{const e=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()===${JSON.stringify(text)});if(!e)return null;e.dataset.videoTarget='yes';return true})()`)}
async function clickText(text){if(!await textButton(text))throw new Error('Missing button '+text);await click('[data-video-target="yes"]');await ev(`document.querySelector('[data-video-target]')?.removeAttribute('data-video-target')`)}
async function waitFor(expression,timeout=300000){const start=Date.now();while(Date.now()-start<timeout){if(await ev(expression))return;await sleep(1000)}throw new Error('Timed out: '+expression+'\n'+await ev('document.body.innerText'))}
await send('Emulation.setDeviceMetricsOverride',{width:1440,height:840,deviceScaleFactor:1,mobile:false});await send('Page.enable');
await send('Page.addScriptToEvaluateOnNewDocument',{source:`document.addEventListener('DOMContentLoaded',()=>{const s=document.createElement('style');s.textContent='.node-row__scenery{display:none!important}';document.head.append(s)})`});
try {
 if(!process.env.RESUME){
 await send('Page.navigate',{url:base+'/'});await waitFor("!!document.querySelector('.nav') || document.body.innerText.includes('Create')");await sleep(1000);
 await segment('launch',async()=>{await hold(12);await click('[data-nav="build"]');await hold(16)});
 await segment('prompt',async()=>{await click('textarea');const prompt='Teach me color theory. I am a beginner. Two units, three short lessons each, with three exercises per lesson. Focus on choosing colors that work together. No web research. Multiple-choice exercises in lesson one. Build it end to end.';for(let i=0;i<prompt.length;i+=3){await send('Input.insertText',{text:prompt.slice(i,i+3)});await snap()}await hold(12);await click('[aria-label="Send"]');await hold(18)});
 await waitFor("!!document.querySelector('.setup-card') || (!document.querySelector('.chat__bubble--thinking') && document.querySelectorAll('.chat__bubble--agent').length>0)");
 console.log('INTERVIEW',await ev('document.body.innerText'));
 if(!await box('.setup-card')){
  await segment('reply',async()=>{await click('textarea');await send('Input.insertText',{text:'Beginner, practical palettes for digital design. Two units of three lessons, three exercises each, no web research. Please build end to end; the setup is ready.'});await hold(10);await click('[aria-label="Send"]');await hold(12)});
  await waitFor("!!document.querySelector('.setup-card')");
 }
 await segment('setup',async()=>{await hold(22);await click('.setup-card button');await hold(30)});
 await segment('building',async()=>{await hold(30)});
 // The initial path and first lesson are generated by the real installed CLI.
 await waitFor("!!document.querySelector('.node[data-current=\"true\"]')",1200000);
 }else{await send('Page.navigate',{url:base+'/course/'+process.env.RESUME});await waitFor("!!document.querySelector('.node[data-current=\"true\"]')");}
 console.log('COURSE READY',await ev('location.pathname'));
 await sleep(2500);
 await segment('path',async()=>{await hold(24);await click('.node[data-current="true"]');await hold(22)});
 await segment('lesson',async()=>{await click('.node-panel__action');await hold(35)});
 await segment('question',async()=>{await clickText('Next');await hold(25)});
 console.log('QUESTION',await ev('document.body.innerText'));
 // Stop here for answer selection after inspecting the authored exercise.
 writeFileSync(new URL('../recording-session.json',import.meta.url),JSON.stringify({endpoint:targets.find(t=>t.type==='page').webSocketDebuggerUrl,port:new URL(endpoint).port}));
 console.log('PAUSED FOR ANSWER',JSON.stringify(await ev('document.body.innerText')));
 // Read the authored answer for a planned correct take; the app grades it normally.
 const course=await(await fetch(base+await ev('location.pathname').then(p=>p.replace('/course/','/api/courses/'))+'?content=1')).json();
 const first=course.units[0].lessons[0];
 async function chooseCorrect(index){
  const ex=first.exercises[index];
  const answer=ex.answer;
  const ok=await ev(`(()=>{const e=[...document.querySelectorAll('.choice')].find(e=>e.textContent.replace(e.querySelector('.choice__key')?.textContent??'','').trim()===${JSON.stringify(answer)});if(!e)return false;e.dataset.correctTarget='yes';return true})()`);
  if(!ok)throw new Error('Expected multiple choice: '+JSON.stringify(ex));
  await click('[data-correct-target="yes"]');
 }
 await segment('answer',async()=>{await chooseCorrect(0);await hold(12);await clickText('Check');await hold(35)});
 await segment('next',async()=>{await clickText('Next');await hold(24)});
 await segment('answer2',async()=>{await chooseCorrect(1);await hold(10);await clickText('Check');await hold(25)});
 await segment('question3',async()=>{await clickText('Next');await hold(20)});
 await segment('answer3',async()=>{await chooseCorrect(2);await hold(8);await clickText('Check');await hold(22)});
 await segment('results',async()=>{await clickText('Next');await hold(35)});
 console.log('CAPTURE COMPLETE');
} finally {writeFileSync(new URL('../src/demo.json',import.meta.url),JSON.stringify(segments));ws.close();proc.kill()}
