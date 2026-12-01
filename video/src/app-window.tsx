// The app window both films are built from: macOS chrome around the web app's
// live UI, driven to story frame `g`, with the pointer and click rings on top.
import React, {useContext, useLayoutEffect, useRef} from 'react';
import {AbsoluteFill, Img, continueRender, delayRender, getInputProps, staticFile} from 'remotion';
import '../../packages/ui/src/styles/app.css';
import './app-viewport.css';
import './style.css';
import {Shell} from '../../packages/ui/src/App';
import {CreateScene} from './scenes/Create';
import {CourseScene} from './scenes/Course';
import {PlayerScene} from './scenes/Player';
import {ResultsScene} from './scenes/Results';
import {clickAge, installStateRules, LayoutContext, NARROW, point, pointer, pressed, ramp, S, story, useInteraction, WIDE} from './frame';

export const C = {ink: '#272622', olive: '#769826', ember: '#ff9d4d', cream: '#fff4dc', lime: '#a1cb35', sun: '#ffde4e'};
const inputs = getInputProps() as {measure?: boolean; wide?: boolean};
export const measuring = Boolean(inputs.measure);
/** Measuring the wide (1280 × 720) layout rather than the windowed one. */
export const measuringWide = Boolean(inputs.wide);

// Nothing is captured until the app's three faces are loaded; the path's trail
// and every text box are measured against them.
// allSettled, not all: Firefox rejects document.fonts.load() with
// "NetworkError" when one face fails, which as an unhandled rejection put an
// error overlay over Studio and never released the render. A face that fails
// is named in the console and the page falls back to the next family.
const fonts = delayRender('Loading the app fonts');
const FACES = ['600 17px "Instrument Sans"', '400 15px "IBM Plex Sans"', '600 15px "IBM Plex Sans"', '500 12px "IBM Plex Mono"', '600 12px "IBM Plex Mono"'];
Promise.allSettled(FACES.map(face => document.fonts.load(face)))
  .then(results => {
    results.forEach((r, i) => r.status === 'rejected' && console.warn(`Font failed to load: ${FACES[i]}`, r.reason));
    return document.fonts.ready;
  })
  .catch(() => undefined)
  .finally(() => continueRender(fonts));

export function Pointer({x, y, pressed = false}: {x: number; y: number; pressed?: boolean}) {
  return <div style={{position: 'absolute', left: x - 3, top: y - 3, transform: `scale(${pressed ? 0.83 : 1})`, transformOrigin: '3px 3px', filter: 'drop-shadow(0 2px 2px #0004)', zIndex: 50}}><svg width="30" height="38" viewBox="0 0 28 36"><path d="M2 2V27l7-6 6 13 5-3-6-12h10Z" fill={C.ink} stroke="white" strokeWidth="2" strokeLinejoin="round" /></svg></div>;
}
export function Pulse({x, y, age}: {x: number; y: number; age: number}) {
  if (age < 0 || age > 13) return null;
  const r = 10 + age * 3;
  return <div style={{position: 'absolute', left: x - r, top: y - r, width: r * 2, height: r * 2, borderRadius: '50%', border: `2px solid ${C.ember}`, opacity: (1 - age / 13) * 0.65, pointerEvents: 'none', zIndex: 40}} />;
}

/** The web app itself, at its real 960 × 560 layout size, zoomed 1.5× like the app zooms <body>. */
export function AppViewport({f}: {f: number}) {
  const root = useRef<HTMLDivElement>(null);
  const layout = useContext(LayoutContext);
  useLayoutEffect(installStateRules, []);
  useInteraction(root, f);
  useMeasure(root, f);
  const onCourse = f >= S.course;
  const swap = ramp(f, S.course, S.course + 6, 0, 1);
  return (
    <div className="app-viewport" ref={root} style={{['--t' as string]: f / story.fps, ['--vw' as string]: `${layout.w}px`, ['--vh' as string]: `${layout.h}px`}}>
      {f < S.notes + 10 && (
        <Shell route={onCourse ? 'course' : 'build'} onNavigate={() => {}} onHome={() => {}}>
          <div style={{opacity: onCourse ? swap : 1}}>{onCourse ? <CourseScene f={f} /> : <CreateScene f={f} />}</div>
        </Shell>
      )}
      {f >= S.notes && f < S.results + 6 && <PlayerScene f={f} />}
      {f >= S.results && <ResultsScene f={f} />}
    </div>
  );
}

/** With --props='{"measure":true}', logs every click target's box in window coordinates. */
function useMeasure(root: React.RefObject<HTMLDivElement | null>, f: number) {
  const layout = useContext(LayoutContext);
  useLayoutEffect(() => {
    if (!measuring || !root.current) return;
    const box = root.current.getBoundingClientRect();
    const scale = box.width / (layout.w * 1.5);
    const bar = layout.wide ? 0 : 44;
    const found: Record<string, {x: number; y: number; w: number; h: number}> = {};
    for (const [name, t] of Object.entries(story.targets as Record<string, {sel?: string; at?: number}>)) {
      if (!t.sel || t.at !== f) continue;
      const el = root.current.querySelector(t.sel);
      if (!el) continue;
      const r = el.getBoundingClientRect();
      found[name] = {x: (r.left - box.left) / scale, y: (r.top - box.top) / scale + bar, w: r.width / scale, h: r.height / scale};
    }
    console.log('MEASURE ' + JSON.stringify(found));
  });
}

/**
 * The app at story frame `g`, with the pointer. Windowed: 1440 × 884 with a
 * title bar around a 960 × 560 layout. Wide: no chrome, a 1280 × 720 layout
 * filling 1920 × 1080, as if full screen on a 1080p display at 150%.
 */
export function AppWindow({g, showPointer = true, css, style, wide = false}: {g: number; showPointer?: boolean; css?: string; style?: React.CSSProperties; wide?: boolean}) {
  const layout = wide ? WIDE : NARROW;
  const p = pointer(g, wide);
  const last = (story.clicks as Array<[number, string]>).filter(([at]) => at <= g).pop();
  const ring = last ? point(last[1], undefined, undefined, wide) : p;
  const w = layout.w * 1.5, h = layout.h * 1.5;
  return (
    <LayoutContext.Provider value={layout}>
      <div style={{position: 'relative', width: w, height: h + (wide ? 0 : 44), background: 'white', borderRadius: wide ? 0 : 15, overflow: 'hidden', boxShadow: wide ? 'none' : '0 22px 65px #2726221a,0 0 0 1px #2726221c', ...style}}>
        {css && <style>{css}</style>}
        {!wide && (
          <div style={{height: 44, background: '#f3f2ef', borderBottom: '1px solid #deddd8', display: 'flex', alignItems: 'center', padding: '0 17px', gap: 9, position: 'relative'}}>
            {['#ff5f57', '#febc2e', '#28c840'].map(c => <div key={c} style={{width: 13, height: 13, borderRadius: '50%', background: c, border: '1px solid #0001'}} />)}
            <span style={{position: 'absolute', left: 0, width: '100%', textAlign: 'center', fontFamily: 'Arial,sans-serif', fontSize: 15, color: '#514f48'}}>Summer Camp</span>
          </div>
        )}
        <div style={{position: 'relative', width: w, height: h, overflow: 'hidden'}}>
          <AppViewport f={g} />
        </div>
        {showPointer && <Pulse x={ring.x} y={ring.y} age={clickAge(g)} />}
        {showPointer && <Pointer x={p.x} y={p.y} pressed={pressed(g)} />}
      </div>
    </LayoutContext.Provider>
  );
}

export function EndCard({t = 99}: {t?: number}) {
  return (
    <AbsoluteFill style={{background: 'white', alignItems: 'center', justifyContent: 'center', fontFamily: 'Instrument,sans-serif', color: C.ink}}>
      <Img src={staticFile('logo.png')} style={{width: 176, height: 176, objectFit: 'contain'}} />
      <div style={{fontSize: 105, fontWeight: 650, letterSpacing: -5, marginTop: 9, lineHeight: 1.2}}>Summer Camp</div>
      <div style={{fontSize: 34, color: C.olive, marginTop: 10, opacity: ramp(t, 8, 16, 0, 1)}}>Follow your curiosity.</div>
      <div style={{fontSize: 23, marginTop: 38, opacity: ramp(t, 14, 22, 0, 1)}}>github.com/NeuralTide/Summer-Camp</div>
      <div style={{fontSize: 16, letterSpacing: 2, fontFamily: 'monospace', marginTop: 22, color: '#5f5b4f', opacity: ramp(t, 18, 26, 0, 1)}}>MY OPEN-SOURCE LEARNING APP</div>
    </AbsoluteFill>
  );
}
