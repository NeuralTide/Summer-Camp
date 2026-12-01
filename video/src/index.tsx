import React from 'react';
import {AbsoluteFill, Audio, Composition, Img, Sequence, registerRoot, spring, staticFile, useCurrentFrame} from 'remotion';
import {AppWindow, C, EndCard, measuring, measuringWide, Pointer, Pulse} from './app-window';
import {HarnessSection, RustSection} from './scenes/Sections';
import {point, ramp, story} from './frame';
import {RevealFilm, revealDuration} from './reveal';

const {openAt, closeAt, duration} = story;

type CameraKey = {f: number; z: number; at?: string; x?: number; y?: number; ax?: number};
/** How far the keyframed moves are taken: 1 is as keyed, 0 is a locked-off wide shot. */
const ZOOM_AMOUNT = 0.5, PAN_AMOUNT = 0.6;
const cameraKeys = (story.camera as CameraKey[]).map(k => {
  const p = k.at ? point(k.at, k.ax ?? 0.5, 0.5) : {x: k.x ?? 720, y: k.y ?? 442};
  return {f: k.f, z: k.z > 1 ? 1 + (k.z - 1) * ZOOM_AMOUNT : k.z, x: 720 + (p.x - 720) * PAN_AMOUNT, y: 442 + (p.y - 442) * PAN_AMOUNT};
});
function rawCamera(f: number) {
  const i = cameraKeys.findIndex(k => k.f > f);
  const a = cameraKeys[Math.max(0, i < 0 ? cameraKeys.length - 1 : i - 1)]!;
  const b = cameraKeys[i < 0 ? cameraKeys.length - 1 : i]!;
  const t = a.f === b.f ? 1 : ramp(f, a.f, b.f, 0, 1);
  return {x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: a.z + (b.z - a.z) * t};
}
/** The keyframed camera, blended with its neighbours (Gaussian, ±14 frames) so a
 *  move eases out of the last one instead of stopping dead at every keyframe. */
const KERNEL = Array.from({length: 29}, (_, i) => Math.exp(-((i - 14) ** 2) / (2 * 6 ** 2)));
const KSUM = KERNEL.reduce((a, b) => a + b, 0);
function camera(f: number) {
  let x = 0, y = 0, z = 0;
  KERNEL.forEach((w, i) => {
    const c = rawCamera(f + i - 14);
    x += c.x * w; y += c.y * w; z += c.z * w;
  });
  return {x: x / KSUM, y: y / KSUM, z: z / KSUM};
}

function IconLaunch() {
  const f = useCurrentFrame();
  const fps = story.fps;
  const pop = spring({frame: f - 2, fps, config: {damping: 9, stiffness: 150, mass: 0.7}});
  const press = f >= 32 ? 1 - 0.1 * (1 - spring({frame: f - 32, fps, config: {damping: 7, stiffness: 260, mass: 0.5}})) : 1;
  const shrink = (0.6 + 0.4 * pop) * ramp(f, 36, 58, 1, 0.25), alpha = ramp(f, 42, 53, 1, 0);
  const px = ramp(f, 5, 30, 1360, 1000), py = ramp(f, 5, 30, 790, 550);
  return <AbsoluteFill style={{opacity: alpha, alignItems: 'center', justifyContent: 'center', fontFamily: 'Instrument,sans-serif', color: C.ink}}><div style={{transform: `scale(${shrink * press})`, filter: 'drop-shadow(0 18px 22px #27262212)'}}><Img src={staticFile('logo.png')} style={{width: 380, height: 380, objectFit: 'contain'}} /></div><div style={{position: 'absolute', top: 764, fontSize: 27, letterSpacing: -0.5, opacity: ramp(f, 0, 14, 0, 1)}}>Summer Camp</div><Pointer x={px} y={py} pressed={f >= 32 && f < 37} /><Pulse x={1000} y={550} age={f - 33} /></AbsoluteFill>;
}

function Window() {
  const f = useCurrentFrame();
  if (f < openAt || f > closeAt + 12) return null;
  const cam = measuring ? {x: 720, y: 442, z: 1} : camera(f);
  // Springs open past full size and settles: a soft overshoot, then a smaller one back.
  const open = spring({frame: f - openAt, fps: story.fps, config: {damping: 11, stiffness: 120, mass: 0.9}});
  const rise = spring({frame: f - openAt, fps: story.fps, config: {damping: 13, stiffness: 90, mass: 1}});
  const exit = ramp(f, closeAt - 9, closeAt + 11, 1, 0);
  return (
    <div style={{position: 'absolute', left: 960, top: 540, transform: `scale(${cam.z}) translate(${-cam.x}px,${-cam.y}px)`, transformOrigin: '0 0', opacity: exit}}>
      <AppWindow g={f} wide={measuringWide} showPointer={f >= 59} style={{transform: measuring ? 'none' : `translateY(${(1 - rise) * 140}px) scale(${0.2 + open * 0.8})`, transformOrigin: '720px 620px', opacity: measuring ? 1 : ramp(f, 38, 45, 0, 1)}} />
    </div>
  );
}

function Close() {
  const f = useCurrentFrame();
  return <div style={{position: 'absolute', inset: 0, opacity: ramp(f, 0, 10, 0, 1), transform: `translateY(${ramp(f, 0, 20, 24, 0)}px)`}}><EndCard /></div>;
}

/** Sections read the absolute frame, like every scene in the app part. */
function Section({kind}: {kind: 'harness' | 'rust'}) {
  const f = useCurrentFrame() + (kind === 'harness' ? story.sections.harness : story.sections.rust);
  return kind === 'harness' ? <HarnessSection f={f} /> : <RustSection f={f} />;
}

function Film() {
  return (
    <AbsoluteFill style={{background: 'white'}}>
      <Sequence durationInFrames={59}><IconLaunch /></Sequence>
      <Window />
      <Sequence from={story.sections.harness} durationInFrames={story.sections.rust - story.sections.harness}><Section kind="harness" /></Sequence>
      <Sequence from={story.sections.rust} durationInFrames={story.sections.end - story.sections.rust}><Section kind="rust" /></Sequence>
      <Sequence from={story.sections.end}><Close /></Sequence>
      {!measuring && <Audio src={staticFile('tactile.wav')} />}
    </AbsoluteFill>
  );
}

registerRoot(() => (
  <>
    <Composition id="SummerCampReveal" component={RevealFilm} width={1920} height={1080} fps={story.fps} durationInFrames={revealDuration} />
    <Composition id="SummerCamp" component={Film} width={1920} height={1080} fps={story.fps} durationInFrames={duration} />
  </>
));
