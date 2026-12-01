// The product-reveal cut. Same live app as the walkthrough, re-sequenced into
// short beats cut to the music: each segment replays a slice of the story
// timeline (sped up or slowed down) full screen, after a title card. Timing is
// in beats of the track (src/reveal.json), so every cut lands on a beat.
import React from 'react';
import {AbsoluteFill, Audio, spring, staticFile, useCurrentFrame} from 'remotion';
import {AppWindow, C, EndCard} from './app-window';
import {HarnessSection, RustSection} from './scenes/Sections';
import {ramp, story} from './frame';
import reveal from './reveal.json';

type Segment = {name: string; beats: number; titleBeats?: number; g?: number[]; focus?: number[]; zoom?: number; bg?: string; caption?: string[]; pointer?: boolean; section?: 'harness' | 'rust'};
const FPS = story.fps;
const {bpm, firstBeat} = reveal.music;
/** Frame of beat `b` in the track. */
export const beatFrame = (b: number) => Math.round((firstBeat + (b * 60) / bpm) * FPS);

const segments = (() => {
  let beat = 0;
  return (reveal.segments as Segment[]).map(s => {
    const out = {...s, from: beatFrame(beat), to: beatFrame(beat + s.beats), beat};
    beat += s.beats;
    return out;
  });
})();
export const revealDuration = Math.round(reveal.duration * FPS);

const bounce = (frame: number, config = {damping: 12, stiffness: 160, mass: 0.8}) => spring({frame, fps: FPS, config});

/** Deterministic pseudo-random per letter, so a frame always draws the same tumble. */
const jitter = (i: number) => {
  const x = Math.sin(i * 12.9898 + 4.1414) * 43758.5453;
  return x - Math.floor(x);
};

/** Big type on colour; every letter drops in on its own, one after another. */
function TitleCard({lines, l, bg}: {lines: string[]; l: number; bg: string}) {
  let n = 0;
  return (
    <AbsoluteFill style={{background: bg, alignItems: 'center', justifyContent: 'center'}}>
      <div style={{fontFamily: 'var(--font-display)', fontWeight: 650, fontSize: 150, letterSpacing: -6, lineHeight: 1.04, color: C.ink, textAlign: 'center'}}>
        {lines.map(line => (
          <div key={line} style={{whiteSpace: 'nowrap'}}>
            {[...line].map((ch, j) => {
              const i = n++;
              // Halfway between the first, bouncier drop and the toned-down one.
              const start = 2 + i * 1.0;
              const p = bounce(l - start, {damping: 12.5, stiffness: 200, mass: 0.6});
              const spin = (jitter(i) - 0.5) * 32;
              return (
                <span key={j} style={{display: 'inline-block', whiteSpace: 'pre', opacity: l < start ? 0 : Math.min(1, p * 2.5),
                  transform: `translateY(${(1 - p) * -200}px) rotate(${(1 - p) * spin}deg)`}}>
                  {ch}
                </span>
              );
            })}
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
}

// ---- The wash between shots ----------------------------------------------
/** A soft fill colour and the bolder accent that leads it across the screen. */
const WASH: Record<string, {fill: string; accent: string}> = {
  '#fff4dc': {fill: '#fff4dc', accent: '#ffde4e'},
  '#ecf4d7': {fill: '#ecf4d7', accent: '#a1cb35'},
  '#fff3c4': {fill: '#fff3c4', accent: '#ffde4e'},
  '#ffe9d6': {fill: '#ffe9d6', accent: '#ff9d4d'},
};
const SECTION_WASH: Record<string, string> = {agents: '#fff3c4', native: '#ecf4d7', logo: '#fff4dc'};
const WASH_FRAMES = 13, ACCENT_LEAD = 3, OVER = 150;
const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);

/** Which side a wash comes in from. */
type Side = 'bottom' | 'left' | 'top' | 'right';
const SIDES: Side[] = ['bottom', 'left', 'top', 'right'];

/**
 * A wash is drawn in its own frame of reference — u runs along the wobbly
 * edge, v is how far it has travelled — and mapped onto the screen for the
 * side it comes from, so one drawing serves all four directions.
 */
const across = (side: Side) => (side === 'bottom' || side === 'top' ? 1920 : 1080);
const travel = (side: Side) => (side === 'bottom' || side === 'top' ? 1080 : 1920);
function toScreen(side: Side, u: number, v: number): [number, number] {
  switch (side) {
    case 'bottom': return [u, v];                 // starts below the frame, moves up
    case 'top': return [u, 1080 - v];             // starts above, moves down
    case 'left': return [1920 - v, u];            // starts off the left edge, moves right
    case 'right': return [v, u];                  // starts off the right edge, moves left
  }
}
/** Where an edge sits `t` (0…1) through its pass, measured along the travel. */
const sweep = (t: number, d: number) => d + OVER - (d + 2 * OVER) * easeInOut(Math.max(0, Math.min(1, t)));
/** The region behind an arriving edge (`behind`) or ahead of a leaving one, as a screen-space path. */
function region(side: Side, base: number, f: number, behind: boolean) {
  const L = across(side), D = travel(side);
  const pts: Array<[number, number]> = [];
  for (let u = -40; u <= L + 40; u += 40) {
    const k = u / L;
    pts.push([u, base + 46 * Math.sin(k * Math.PI * 2 * 1.2 + f * 0.33) + 24 * Math.sin(k * Math.PI * 2 * 2.9 - f * 0.47 + 1.3) + 70 * (k - 0.5)]);
  }
  const far = behind ? D + 260 : -260;
  pts.push([L + 40, far], [-40, far]);
  return 'M ' + pts.map(([u, v]) => toScreen(side, u, v).map(n => n.toFixed(1)).join(' ')).join(' L ') + ' Z';
}

type Wash = {color: string; side: Side; title?: (typeof segments)[number]; arrive?: number; leave?: number};
/** Every wash in the film: arriving at each cut, leaving after it, or both. */
let washList: Wash[] | null = null;
const washes = (): Wash[] => washList ??= (() => {
  const out: Wash[] = [];
  let n = 0;
  const next = () => SIDES[n++ % SIDES.length]!;
  segments.forEach((s, i) => {
    if (i === 0) return;
    if (s.caption) {
      out.push({color: s.bg!, side: next(), title: s, arrive: s.from});                 // covers, becomes the title card
      out.push({color: s.bg!, side: next(), title: s, leave: s.from + titleFrames(s)}); // leaves another way, carrying the title
    } else {
      out.push({color: SECTION_WASH[s.name] ?? '#fff4dc', side: next(), arrive: s.from, leave: s.from}); // a full pass
    }
  });
  return out;
})();

function Washes({f}: {f: number}) {
  const layers: React.ReactNode[] = [];
  washes().forEach((w, k) => {
    const {fill, accent} = WASH[w.color] ?? WASH['#fff4dc']!;
    const draw = (key: string, color: string, d: string, content?: React.ReactNode) => layers.push(
      content
        ? <div key={key} style={{position: 'absolute', inset: 0, clipPath: `path('${d}')`}}>{content}</div>
        : <svg key={key} width={1920} height={1080} style={{position: 'absolute', inset: 0}}><path d={d} fill={color} /></svg>,
    );
    const title = w.title ? <TitleCard lines={w.title.caption!} l={f - w.title.from} bg={fill} /> : undefined;
    if (w.arrive !== undefined && f >= w.arrive - WASH_FRAMES - ACCENT_LEAD && f < w.arrive) {
      const t = (f - (w.arrive - WASH_FRAMES)) / WASH_FRAMES, D = travel(w.side);
      draw(`a${k}`, accent, region(w.side, sweep(t + ACCENT_LEAD / WASH_FRAMES, D), f, true));
      draw(`m${k}`, fill, region(w.side, sweep(t, D), f, true), title);
    }
    if (w.leave !== undefined && f >= w.leave && f < w.leave + WASH_FRAMES + ACCENT_LEAD) {
      const t = (f - w.leave) / WASH_FRAMES, D = travel(w.side);
      draw(`b${k}`, accent, region(w.side, sweep(t - ACCENT_LEAD / WASH_FRAMES, D), f, false));
      draw(`n${k}`, fill, region(w.side, sweep(t, D), f, false), title);
    }
  });
  return <>{layers}</>;
}

/** Lights the course path up node by node, the trail drawing down behind them. */
function pathCss(l: number) {
  const rules = [`.app-viewport .course-head, .app-viewport .course-rail { opacity: ${ramp(l, 2, 10, 0, 1)}; }`];
  for (let u = 1; u <= 2; u++) {
    const start = 8 + (u - 1) * 16;
    rules.push(`.app-viewport section:nth-of-type(${u}) .unit-head { opacity: ${ramp(l, start - 4, start + 2, 0, 1)}; transform: translateY(${ramp(l, start - 4, start + 4, 14, 0)}px); }`);
    rules.push(`.app-viewport section:nth-of-type(${u}) .path__line { clip-path: inset(0 0 ${ramp(l, start, start + 22, 100, 0)}% 0); }`);
    for (let k = 1; k <= 3; k++) {
      const p = bounce(l - start - (k - 1) * 6, {damping: 9, stiffness: 190, mass: 0.6});
      rules.push(`.app-viewport section:nth-of-type(${u}) .node-row:nth-child(${k + 1}) .node-row__rail { transform: scale(${p}); opacity: ${Math.min(1, p * 2)}; }`);
    }
  }
  return rules.join('\n');
}

/** Beats of title card before the app, for segments with a caption (titleBeats overrides). */
export const TITLE_BEATS = 2;
const titleFrames = (s: (typeof segments)[number]) => (s.caption ? beatFrame(s.beat + (s.titleBeats ?? TITLE_BEATS)) - s.from : 0);

/** Keeps a shot inside the full-screen app (1920 × 1080), so no edge ever shows. */
function clampFocus(x: number, y: number, z: number) {
  const hw = 960 / z, hh = 540 / z;
  return {x: Math.min(1920 - hw, Math.max(hw, x)), y: Math.min(1080 - hh, Math.max(hh, y))};
}

function Hit({s, f}: {s: (typeof segments)[number]; f: number}) {
  const title = titleFrames(s);
  if (f - s.from < title) return <TitleCard lines={s.caption!} l={f - s.from} bg={s.bg!} />;
  // The app part: the whole frame, cut in on the beat with a small punch-in.
  const l = f - s.from - title;
  const len = s.to - s.from - title;
  const [g0, g1] = s.g!;
  const g = g0 + (g1 - g0) * Math.min(1, l / len);
  const punch = 1 + 0.03 * (1 - bounce(l, {damping: 14, stiffness: 180, mass: 0.8}));
  const zoom = s.zoom! * (1 + 0.02 * (l / len)) * punch;   // slow push across the beat
  const {x, y} = clampFocus(s.focus![0]!, s.focus![1]!, zoom);
  return (
    <AbsoluteFill style={{background: 'white', overflow: 'hidden'}}>
      <div style={{position: 'absolute', left: 960, top: 540, transform: `scale(${zoom}) translate(${-x}px,${-y}px)`, transformOrigin: '0 0'}}>
        <AppWindow wide g={g} showPointer={s.pointer !== false} css={s.name === 'reveal' ? pathCss(l) : undefined} />
      </div>
    </AbsoluteFill>
  );
}

function SectionBeat({s, f}: {s: (typeof segments)[number]; f: number}) {
  const start = s.section === 'harness' ? story.sections.harness : story.sections.rust;
  const end = s.section === 'harness' ? story.sections.rust : story.sections.end;
  // Plays the section's own animation across this segment's beats.
  const g = start + (end - start) * ((f - s.from) / (s.to - s.from));
  return s.section === 'harness' ? <HarnessSection f={g} /> : <RustSection f={g} />;
}

function Logo({s, f}: {s: (typeof segments)[number]; f: number}) {
  const l = f - s.from;
  const pop = bounce(l, {damping: 10, stiffness: 170, mass: 0.7});
  const hit = beatFrame(reveal.music.finalHit) - s.from; // the track's last hit
  const thump = l >= hit ? 1 + 0.05 * (1 - bounce(l - hit, {damping: 8, stiffness: 300, mass: 0.5})) : 1;
  return (
    <div style={{position: 'absolute', inset: 0, transform: `scale(${(0.85 + 0.15 * pop) * thump})`, opacity: Math.min(1, pop * 2)}}>
      <EndCard t={l} />
    </div>
  );
}

export function RevealFilm() {
  const f = useCurrentFrame();
  const s = segments.find(x => f >= x.from && f < x.to) ?? segments[segments.length - 1]!;
  return (
    <AbsoluteFill style={{background: 'white'}}>
      {s.section ? <SectionBeat s={s} f={f} /> : s.name === 'logo' ? <Logo s={s} f={f} /> : <Hit s={s} f={f} />}
      <Washes f={f} />
      <Audio src={staticFile('reveal-mix.wav')} />
    </AbsoluteFill>
  );
}

