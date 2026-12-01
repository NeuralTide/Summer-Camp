// The results screen from packages/ui/src/screens/ResultsScreen.tsx, for a
// lesson passed two of three first try. Its confetti is redrawn here from a
// fixed seed and the frame, since the app's uses Math.random and a timer.
import React, {useContext} from 'react';
import {IconBolt, IconFlame, IconStar} from '../../../packages/ui/src/components/Icons';
import {course} from '../data';
import {FPS, LayoutContext, ramp, S} from '../frame';

const XP = 2 * 10 + 20; // two right first try, plus passing the lesson (core/src/progress.ts)

function seeded(seed: number) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const rnd = seeded(7);
const PIECES = Array.from({length: 40}, () => ({
  left: rnd() * 100, delay: rnd() * 0.35, duration: 1.6 + rnd() * 1.1, size: 6 + rnd() * 7, rotate: rnd() * 360,
}));

function Confetti({t, colors}: {t: number; colors: string[]}) {
  const fall = useContext(LayoutContext).h * 1.08; // the app's 108vh
  return (
    <div className="confetti" aria-hidden="true">
      {PIECES.map((p, i) => {
        const k = Math.max(0, Math.min(1, (t - p.delay) / p.duration));
        // The app's curve, cubic-bezier(0.3, 0.7, 0.6, 1), close enough by an ease-out.
        const e = 1 - Math.pow(1 - k, 2.2);
        return (
          <span key={i} style={{
            position: 'absolute', left: `${p.left}%`, top: '-6%', width: p.size, height: p.size * 0.55,
            background: colors[i % colors.length], border: '1px solid var(--ink)', borderRadius: 2,
            transform: `translateY(${e * fall}px) rotate(${p.rotate + e * 760}deg)`, opacity: 1 - e,
          }} />
        );
      })}
    </div>
  );
}

export function ResultsScene({f}: {f: number}) {
  const t = (f - S.results) / FPS;
  const count = (to: number, a: number) => Math.round(ramp(f, S.results + a, S.results + a + 18, 0, to));
  const pop = (a: number) => ({opacity: ramp(f, S.results + a, S.results + a + 6, 0, 1), transform: `translateY(${ramp(f, S.results + a, S.results + a + 10, 12, 0)}px)`});
  return (
    <div className="results" style={{opacity: ramp(f, S.results, S.results + 5, 0, 1)}}>
      <Confetti t={t} colors={[course.color, 'var(--gold)', 'var(--correct)', '#fff']} />
      <div className="results__inner">
        <div style={{fontSize: 60, ...pop(0)}}>🎉</div>
        <h1 className="results__title" style={pop(3)}>Lesson complete!</h1>
        <p className="muted" style={pop(5)}>2 of 3 correct on the first try.</p>
        <div className="tiles" style={pop(8)}>
          <div className="tile-stat" style={{['--tile-accent' as string]: 'var(--gold)'}}>
            <div className="tile-stat__label"><IconBolt size={13} /> XP</div>
            <div className="tile-stat__value">+{count(XP, 10)}</div>
          </div>
          <div className="tile-stat" style={{['--tile-accent' as string]: course.color}}>
            <div className="tile-stat__label">Score</div>
            <div className="tile-stat__value">{count(67, 12)}%</div>
          </div>
          <div className="tile-stat" style={{['--tile-accent' as string]: 'var(--flame)'}}>
            <div className="tile-stat__label"><IconFlame size={13} /> Streak</div>
            <div className="tile-stat__value">{f >= S.results + 26 ? 1 : 0}</div>
          </div>
        </div>
        <div className="notice notice--info" style={{justifyContent: 'center', marginBottom: 20, ...pop(22)}}>
          <IconStar size={18} />
          Crown earned — the next lesson just unlocked.
        </div>
        <button className="btn btn--primary btn--lg" style={{background: course.color, ...pop(26)}}>Continue</button>
      </div>
    </div>
  );
}
