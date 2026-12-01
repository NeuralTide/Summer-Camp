// The two closing beats after the walkthrough: the agents Summer Camp can
// drive, and what the desktop app is built on. Pills and cards use the app's
// own classes (suggestion-pill, card, eyebrow) at 2× so they read as the app.
import React from 'react';
import {AbsoluteFill, Img, spring, staticFile} from 'remotion';
import {ramp, story} from '../frame';

const ink = '#272622';
const display: React.CSSProperties = {fontFamily: 'var(--font-display)', color: ink, letterSpacing: -2, lineHeight: 1.05, margin: 0};

/** The built-in drivers in crates/camp-harness, plus its custom-command driver. */
const AGENTS = [
  {badge: 'Anthropic', title: 'Claude Code', color: '#ff9d4d'},
  {badge: 'OpenAI', title: 'Codex', color: '#a1cb35'},
  {badge: 'Cursor', title: 'Cursor Agent', color: '#ffde4e'},
  {badge: 'Google', title: 'Gemini CLI', color: '#769826'},
  {badge: 'Custom', title: 'Any CLI you set up', color: '#a1cb35'},
];

const bounce = (frame: number, config = {damping: 10, stiffness: 140, mass: 0.8}) => spring({frame, fps: story.fps, config});

export function HarnessSection({f}: {f: number}) {
  const start = story.sections.harness, end = story.sections.rust;
  const l = f - start;
  const exit = ramp(f, end - 10, end, 1, 0);
  const cx = 960, cy = 590;
  const icon = bounce(l - 2);
  return (
    <AbsoluteFill style={{background: 'white', opacity: exit}}>
      <div style={{position: 'absolute', top: 92, width: '100%', textAlign: 'center', opacity: ramp(l, 4, 14, 0, 1), transform: `translateY(${ramp(l, 4, 18, 20, 0)}px)`}}>
        <h1 style={{...display, fontSize: 76, fontWeight: 650}}>Bring your own agent.</h1>
        <p style={{fontFamily: 'var(--font-body)', fontSize: 27, color: '#5f5b4f', margin: '18px 0 0'}}>
          Summer Camp drives the coding agent you already use. It needs no API key of its own.
        </p>
      </div>
      {AGENTS.map((a, i) => {
        const appear = bounce(l - 14 - i * 7);
        const angle = (i / AGENTS.length) * Math.PI * 2 + l * 0.011 - Math.PI / 2;
        const depth = Math.sin(angle); // -1 behind the icon, +1 in front
        const r = 0.35 + 0.65 * appear;
        const x = cx + Math.cos(angle) * 560 * r, y = cy + depth * 190 * r;
        const scale = (0.82 + 0.18 * (depth + 1) / 2) * appear;
        return (
          <div key={a.title} style={{position: 'absolute', left: x, top: y, transform: `translate(-50%,-50%) scale(${scale})`, zIndex: depth > 0 ? 3 : 1, opacity: Math.min(1, appear * 1.4) * (0.7 + 0.3 * (depth + 1) / 2)}}>
            <div style={{zoom: 2}}>
              <span className="suggestion-pill" style={{['--card-accent' as string]: a.color, whiteSpace: 'nowrap'}}>
                <span className="suggestion-pill__badge">{a.badge}</span>
                {a.title}
              </span>
            </div>
          </div>
        );
      })}
      <div style={{position: 'absolute', left: cx, top: cy, transform: `translate(-50%,-50%) scale(${0.4 + 0.6 * icon})`, zIndex: 2, filter: 'drop-shadow(0 22px 26px #27262222)'}}>
        <Img src={staticFile('logo.png')} style={{width: 250, height: 250, objectFit: 'contain'}} />
      </div>
    </AbsoluteFill>
  );
}

const CARDS = [
  {eyebrow: 'Language', value: 'Rust', note: 'A native desktop app'},
  {eyebrow: 'Renderer', value: 'GPUI', note: 'Every frame drawn on the GPU'},
  {eyebrow: 'Graphics', value: 'Vulkan · Metal · DX11', note: 'Linux, macOS and Windows'},
];

/** A field of small tiles with a lime wave rolling through: pixels being shaded. */
function TileField({l}: {l: number}) {
  const cols = 32, rows = 18, size = 60;
  const cells = [];
  for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
    const wave = Math.sin(c * 0.35 + r * 0.22 - l * 0.16);
    const lit = Math.max(0, wave) ** 6;
    const shown = ramp(l, (c + r) * 0.6, (c + r) * 0.6 + 10, 0, 1);
    cells.push(<div key={`${r}-${c}`} style={{position: 'absolute', left: c * size + 6, top: r * size + 6, width: size - 12, height: size - 12, borderRadius: 9,
      background: lit > 0.02 ? `color-mix(in srgb, #a1cb35 ${Math.round(lit * 55)}%, #fff4dc)` : '#fff4dc', opacity: shown * 0.75}} />);
  }
  return <div style={{position: 'absolute', inset: 0}}>{cells}</div>;
}

export function RustSection({f}: {f: number}) {
  const start = story.sections.rust, end = story.sections.end;
  const l = f - start;
  const exit = ramp(f, end - 10, end, 1, 0);
  return (
    <AbsoluteFill style={{background: 'white', opacity: ramp(l, 0, 8, 0, 1) * exit}}>
      <TileField l={l} />
      <AbsoluteFill style={{background: 'radial-gradient(ellipse 62% 58% at 50% 52%, #fff 55%, #fff0 100%)'}} />
      <div style={{position: 'absolute', top: 150, width: '100%', textAlign: 'center', opacity: ramp(l, 4, 14, 0, 1), transform: `translateY(${ramp(l, 4, 18, 20, 0)}px)`}}>
        <h1 style={{...display, fontSize: 84, fontWeight: 650}}>Native. Rust. On the GPU.</h1>
      </div>
      <div style={{position: 'absolute', top: 400, width: '100%', display: 'flex', justifyContent: 'center', gap: 34}}>
        {CARDS.map((c, i) => {
          const pop = bounce(l - 22 - i * 12, {damping: 9, stiffness: 170, mass: 0.7});
          return (
            <div key={c.value} style={{transform: `translateY(${(1 - pop) * 60}px) scale(${0.6 + 0.4 * pop})`, opacity: Math.min(1, pop * 1.5)}}>
              <div style={{zoom: 2}}>
                <div className="card" style={{width: 250, height: 128, padding: '18px 20px', textAlign: 'left', display: 'flex', flexDirection: 'column', boxSizing: 'border-box'}}>
                  <div className="eyebrow" style={{marginBottom: 8}}>{c.eyebrow}</div>
                  <div style={{fontFamily: 'var(--font-display)', fontWeight: 650, fontSize: c.value.length > 8 ? 19 : 30, lineHeight: 1.15, color: ink}}>{c.value}</div>
                  <div className="faint" style={{fontSize: 12.5, marginTop: 'auto'}}>{c.note}</div>
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
}
