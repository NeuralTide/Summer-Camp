// The Create screen from packages/ui/src/screens/BuildScreen.tsx, with its
// state (draft, transcript, setup card) read from the frame instead of input.
import React from 'react';
import {IconGear} from '../../../packages/ui/src/components/Icons';
import {renderMarkdown} from '../../../packages/ui/src/lib/markdown';
import {ramp, since, story, typedCount} from '../frame';

const SUGGESTIONS = [
  {badge: 'Science', title: 'How ferrofluids work', color: '#769826'},
  {badge: 'History', title: 'The French Revolution', color: '#ffde4e'},
  {badge: 'Math', title: 'Bayesian statistics', color: '#a1cb35'},
  {badge: 'Games', title: 'Chess openings', color: '#ff9d4d'},
  {badge: 'CS', title: 'How compilers work', color: '#769826'},
  {badge: 'AI', title: 'How transformers work', color: '#769826'},
];

// Scripted for the edit: what the interview settles for this course.
const REPLY = "Good pick. I'll keep it to two short units: **reading starlight**, then **the life of a star**, with a quick check after every lesson.";

/** Same box as `.composer textarea`, drawn as a div so the caret is ours to place. */
const field: React.CSSProperties = {
  width: '100%', fontSize: 15, lineHeight: 1.5, minHeight: 26, padding: 2,
  fontFamily: 'var(--font-body)', color: 'var(--ink)', whiteSpace: 'pre-wrap',
};

export function CreateScene({f}: {f: number}) {
  const {start, end, text} = story.typing;
  const started = f >= story.chatAt;
  const typed = started ? '' : text.slice(0, typedCount(f, start, end, text.length));
  const focused = f >= 96 && !started;
  const caretOn = focused && (f < end + 2 || Math.floor((f - end) / 8) % 2 === 0);
  const replied = f >= story.replyAt;

  return (
    <div className={`page${started ? ' page--chat' : ''}`}>
      <div className={`create${started ? ' create--chat' : ''}`}>
        {!started && (
          <>
            <h1>What do you want to learn?</h1>
            <p>Tell it what you're curious about. It'll ask a couple of questions, then build the course.</p>
            <div className="suggestions">
              <div className="suggestions__track">
                {[...SUGGESTIONS, ...SUGGESTIONS].map((s, i) => (
                  <button key={i} className="suggestion-pill" style={{['--card-accent' as string]: s.color}}>
                    <span className="suggestion-pill__badge">{s.badge}</span>
                    {s.title}
                  </button>
                ))}
              </div>
            </div>
          </>
        )}

        {started && (
          <div className="chat" style={{['--t' as string]: since(f, story.chatAt)}}>
            <div className="chat__row chat__row--you">
              <div className="chat__bubble chat__bubble--you">{text}</div>
            </div>
            {!replied ? (
              <div className="chat__row chat__row--agent">
                <div className="chat__bubble chat__bubble--agent chat__bubble--thinking">
                  <span className="spinner" />
                  Reading the map…
                </div>
              </div>
            ) : (
              <div style={{display: 'contents', ['--t' as string]: since(f, story.replyAt)}}>
                <div className="chat__row chat__row--agent" style={{opacity: ramp(f, story.replyAt, story.replyAt + 6, 0, 1)}}>
                  <div className="chat__bubble chat__bubble--agent article article--compact" dangerouslySetInnerHTML={{__html: renderMarkdown(REPLY)}} />
                </div>
                <div style={{opacity: ramp(f, story.replyAt + 4, story.replyAt + 12, 0, 1), transform: `translateY(${ramp(f, story.replyAt + 4, story.replyAt + 14, 10, 0)}px)`}}>
                  <SetupCard building={f >= 232} />
                </div>
              </div>
            )}
          </div>
        )}

        <div className="composer-wrap" style={{['--t' as string]: started ? since(f, story.chatAt) : 99}}>
          <div className="composer">
            <div data-target="composer" style={field}>
              {typed ? typed : <span style={{color: 'var(--ink-faint)'}}>{started ? 'Reply…' : 'I want to learn about…'}</span>}
              {caretOn && <span style={{display: 'inline-block', width: 1.5, height: 18, background: 'var(--ink)', verticalAlign: -3, marginLeft: typed ? 1 : -0.5}} />}
            </div>
            <div className="composer__row">
              <button className="composer__chip" type="button">
                <IconGear size={13} />
                <span>Claude Code</span>
                <span className="composer__chip-sep">·</span>
                <span>default</span>
                <span className="composer__chip-sep">·</span>
                <span>default</span>
              </button>
              <div className="composer__spacer" />
              <button className="btn btn--primary btn--round composer__send" disabled={!typed.trim() || (started && !replied)} aria-label="Send">
                {started && !replied ? '…' : '↑'}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function SetupCard({building}: {building: boolean}) {
  const facts: Array<[string, string]> = [
    ['Level', 'Intermediate'],
    ['Size', 'up to 2 units × 3 lessons'],
    ['Exercises', 'up to 3 per lesson'],
    ['Research', 'Model knowledge only'],
    ['Mode', 'Built end to end'],
  ];
  return (
    <div className="setup-card">
      <div className="eyebrow">Ready to build</div>
      <h3 className="setup-card__title">High-school astronomy</h3>
      <dl className="setup-card__facts">
        {facts.map(([label, value]) => (
          <div key={label} className="setup-card__fact"><dt>{label}</dt><dd>{value}</dd></div>
        ))}
      </dl>
      <button className="btn btn--primary btn--lg" disabled={building}>{building ? 'Starting…' : 'Build it'}</button>
    </div>
  );
}
