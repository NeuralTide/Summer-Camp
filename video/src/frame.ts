// Frame-level helpers shared by the scenes: the timeline, easing, where the
// pointer is, and which element it is hovering or pressing.
import {Easing, interpolate} from 'remotion';
import {createContext, useLayoutEffect, type RefObject} from 'react';
import story from './story.json';
import measured from './targets.json';
import measuredWide from './targets-wide.json';

export {story};
export const S = story.scenes;
export const FPS = story.fps;

const ease = Easing.bezier(0.42, 0, 0.3, 1);
export const ramp = (f: number, a: number, b: number, x: number, y: number) =>
  interpolate(f, [a, b], [x, y], {easing: ease, extrapolateLeft: 'clamp', extrapolateRight: 'clamp'});
/** Characters of `text` typed by frame f: evenly paced, character i lands at
 *  start + (i + 1) / n × (end - start). The audio scripts place key sounds on
 *  exactly those frames, so keep the two in step. */
export const typedCount = (f: number, start: number, end: number, n: number) =>
  Math.max(0, Math.min(n, Math.floor(((f - start) / (end - start)) * n + 1e-6)));
/** Seconds since `start`, for the --t that seeks the app's CSS animations. */
export const since = (f: number, start: number) => (f - start) / FPS;

type Target = {x?: number; y?: number; sel?: string; at?: number; ax?: number; ay?: number};
const targets = story.targets as Record<string, Target>;
type Rects = Record<string, {x: number; y: number; w: number; h: number}>;
const rects = measured as Rects;
const rectsWide = measuredWide as Rects;

/** The app's layout size: 960 × 560 in a window (walkthrough), or 1280 × 720 filling a 1080p frame (reveal). */
export type Layout = {w: number; h: number; wide: boolean};
export const NARROW: Layout = {w: 960, h: 560, wide: false};
export const WIDE: Layout = {w: 1280, h: 720, wide: true};
export const LayoutContext = createContext<Layout>(NARROW);

/** A target's point in window coordinates (1440 × 884 with the title bar, or 1920 × 1080 wide). */
export function point(name: string, ax?: number, ay?: number, wide = false): {x: number; y: number} {
  const t = targets[name];
  if (!t) throw new Error(`Unknown target ${name}`);
  if (t.x !== undefined && t.y !== undefined) return wide ? {x: t.x * 4 / 3, y: (t.y - 44) * 4 / 3} : {x: t.x, y: t.y};
  const r = (wide ? rectsWide : rects)[name];
  if (!r) return wide ? {x: 960, y: 540} : {x: 720, y: 442};
  return {x: r.x + r.w * (ax ?? t.ax ?? 0.5), y: r.y + r.h * (ay ?? t.ay ?? 0.5)};
}

const keys = story.cursor as Array<[number, string]>;
export function pointer(f: number, wide = false): {x: number; y: number} {
  if (f <= keys[0]![0]) return point(keys[0]![1], undefined, undefined, wide);
  for (let i = 1; i < keys.length; i++) {
    const [fb, b] = keys[i]!;
    if (f <= fb) {
      const [fa, a] = keys[i - 1]!;
      const pa = point(a, undefined, undefined, wide), pb = point(b, undefined, undefined, wide);
      return {x: ramp(f, fa, fb, pa.x, pb.x), y: ramp(f, fa, fb, pa.y, pb.y)};
    }
  }
  return point(keys[keys.length - 1]![1], undefined, undefined, wide);
}

const clicks = story.clicks as Array<[number, string]>;
/** Frames since the most recent click, or Infinity. */
export function clickAge(f: number): number {
  let age = Infinity;
  for (const [at] of clicks) if (f >= at) age = f - at;
  return age;
}
export const pressed = (f: number) => clickAge(f) < 4;

/** The target under the pointer: hovered while it rests there, pressed for the click. */
function interaction(f: number): {name: string; press: boolean} | null {
  for (const [at, name] of clicks) {
    if (f >= at && f < at + 4) return {name, press: true};
  }
  for (let i = 1; i < keys.length; i++) {
    const [fa, a] = keys[i - 1]!;
    const [fb, b] = keys[i]!;
    if (a === b && f >= fa && f <= fb && targets[a]?.sel) return {name: a, press: false};
  }
  return null;
}

/**
 * Puts data-hover / data-press on whatever the pointer is over. The app's own
 * :hover and :active rules are copied onto those attributes (installStateRules),
 * so the press is the real one, ledge and all, without any real input.
 */
export function useInteraction(root: RefObject<HTMLElement | null>, f: number) {
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    el.querySelectorAll('[data-hover],[data-press]').forEach(n => {
      n.removeAttribute('data-hover');
      n.removeAttribute('data-press');
    });
    const hit = interaction(f);
    const sel = hit && targets[hit.name]?.sel;
    if (!sel) return;
    const node = el.querySelector(sel);
    if (!node) return;
    node.setAttribute('data-hover', '');
    if (hit.press) node.setAttribute('data-press', '');
  });
}

let installed = false;
/** Restates every :hover / :active rule in the loaded stylesheets as [data-hover] / [data-press]. */
export function installStateRules() {
  if (installed || typeof document === 'undefined') return;
  installed = true;
  const out: string[] = [];
  const visit = (rules: CSSRuleList) => {
    for (const rule of Array.from(rules)) {
      if (rule instanceof CSSStyleRule && /:(hover|active)/.test(rule.selectorText)) {
        const sel = rule.selectorText.replace(/:hover/g, '[data-hover]').replace(/:active/g, '[data-press]');
        out.push(`${sel}{${rule.style.cssText}}`);
      } else if (rule instanceof CSSMediaRule && !/reduced-motion|max-width/.test(rule.conditionText)) {
        visit(rule.cssRules);
      }
    }
  };
  for (const sheet of Array.from(document.styleSheets)) {
    try { visit(sheet.cssRules); } catch { /* cross-origin sheet */ }
  }
  const style = document.createElement('style');
  style.dataset.videoStates = '';
  style.textContent = out.join('\n');
  document.head.append(style);
}
