// The two side panels of the lesson player: the source viewer from
// packages/ui/src/components/SourcedNotes.tsx and the tutor dock from
// components/LessonChat.tsx. Same markup; contents set by the frame.
import React, {useLayoutEffect, useRef} from 'react';
import {IconCross, IconInfo} from '../../../packages/ui/src/components/Icons';
import {renderMarkdown} from '../../../packages/ui/src/lib/markdown';
import source from '../../demo-data/sources/fraunhofer-lines.json';
import {lesson} from '../data';
import {ramp, since, story, typedCount} from '../frame';

const cite = source.citation;

/** Width of a dock, 0 … half the layout, sliding with the app's own 0.28 s panel ease. */
export function dockWidth(f: number, openAt: number, closeAt: number, layoutWidth: number) {
  const full = layoutWidth / 2;
  if (f < openAt || f >= closeAt + 9) return 0;
  return f < closeAt ? ramp(f, openAt, openAt + 8, 0, full) : ramp(f, closeAt, closeAt + 8, full, 0);
}

/** Lesson notes with the cited paragraph marked the way SourcedNotes marks it. */
export function sourcedHtml(html: string) {
  const first = cite.block.slice(0, 40);
  return html.replace(`<p>${first}`, `<p data-sourced="${cite.support}" role="button" tabindex="0" aria-label="Check this against ${source.title}">${first}`);
}

export function SourcedSummary({prose}: {prose: number}) {
  return (
    <p className="sourced__summary">
      <IconInfo size={13} />
      {`1 of ${prose} paragraphs cited by the author — hover one to check it.`}
    </p>
  );
}

// badgeText / footerText from SourcedNotes, for a verified restatement.
const badge = `Restates the source · ${Math.round(cite.score * 100)}% of its wording`;
const footer = 'The highlighted quote was found in this page before the lesson was saved. This paragraph puts it in other words, and most of its wording traces back here.';

export function SourceViewer({f}: {f: number}) {
  const {openAt, closeAt} = story.citation;
  const page = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  // PlainArchive scrolls the highlight to the middle on open. Done with a
  // transform: a scrollTop on this zoomed, animated panel is not reliably
  // painted in a captured frame.
  useLayoutEffect(() => {
    const mark = body.current?.querySelector('mark');
    if (!page.current || !body.current || !mark) return;
    const max = body.current.offsetHeight - page.current.clientHeight + 60;
    const y = Math.max(0, Math.min(max, mark.offsetTop - page.current.clientHeight / 2 + mark.offsetHeight / 2));
    body.current.style.transform = `translateY(${-y}px)`;
  });
  if (f < openAt || f >= closeAt + 9) return null;
  const out = f >= closeAt ? ramp(f, closeAt, closeAt + 8, 0, -100) : 0;
  return (
    <div className="viewer" role="dialog" aria-label="Source" style={{['--t' as string]: since(f, openAt), ...(out ? {transform: `translateX(${out}%)`} : {})}}>
      <div className="viewer__bar">
        <div className="viewer__id">
          <span className={`viewer__badge viewer__badge--${cite.support}`}>{badge}</span>
          <strong>{source.title}</strong>
          <a className="viewer__url">{source.url}</a>
        </div>
        <button className="viewer__close" aria-label="Close"><IconCross size={16} /></button>
      </div>
      <div className="viewer__page" ref={page} style={{overflow: 'hidden'}}>
        <div ref={body}>
          {source.text.slice(0, cite.start)}
          <mark>{source.text.slice(cite.start, cite.end)}</mark>
          {source.text.slice(cite.end)}
        </div>
      </div>
      <div className="viewer__foot faint">{footer}</div>
    </div>
  );
}

const STARTERS = ['Explain this more simply', 'Why does that follow?', 'Give me another example'];
// Scripted for the edit, in the tutor's voice; not a recorded agent turn.
const REPLY = 'Think of a stove ring heating up: it glows dull red, then orange, then nearly white. A star works the same way. **The hotter the gas, the more of its light comes out at short wavelengths**, the blue end of the spectrum, so a hot star looks blue-white.';

export function TutorDock({f}: {f: number}) {
  const t = story.tutor;
  if (f < t.openAt || f >= t.closeAt + 9) return null;
  const out = f >= t.closeAt ? ramp(f, t.closeAt, t.closeAt + 8, 0, 100) : 0;
  const asked = f >= t.askAt;
  const draft = asked ? '' : t.typing.text.slice(0, typedCount(f, t.typing.start, t.typing.end, t.typing.text.length));
  const focused = f >= t.typing.start - 4 && !asked;
  const caret = focused && (f < t.typing.end + 2 || Math.floor((f - t.typing.end) / 8) % 2 === 0);
  const words = REPLY.split(' ');
  const shown = f < t.replyAt ? 0 : Math.ceil(ramp(f, t.replyAt, t.replyEnd, 0, words.length));
  const streaming = shown > 0 && shown < words.length;
  return (
    <aside className="chat-dock" aria-label="Ask about this lesson" style={{['--t' as string]: since(f, t.openAt), ...(out ? {transform: `translateX(${out}%)`} : {})}}>
      <div className="chat-dock__bar">
        <div className="chat-dock__id">
          <span className="eyebrow">Tutor</span>
          <strong>{lesson.title}</strong>
        </div>
        <button className="viewer__close" aria-label="Close"><IconCross size={16} /></button>
      </div>
      <div className="chat-dock__feed">
        {!asked && (
          <p className="chat-dock__empty faint">
            Ask anything about this lesson. The tutor can see what you are reading and the sources behind it — it will not hand you an exercise answer, but it will help you get there.
          </p>
        )}
        <div className="chat" style={{['--t' as string]: since(f, t.askAt)}}>
          {asked && (
            <div className="chat__row chat__row--you"><div className="chat__bubble chat__bubble--you">{t.typing.text}</div></div>
          )}
          {asked && shown === 0 && (
            <div className="chat__row chat__row--agent">
              <div className="chat__bubble chat__bubble--agent chat__bubble--thinking"><span className="spinner" />Thinking</div>
            </div>
          )}
          {shown > 0 && (
            <div className="chat__row chat__row--agent">
              <div className={`chat__bubble chat__bubble--agent article article--compact${streaming ? ' chat__bubble--streaming' : ''}`}
                dangerouslySetInnerHTML={{__html: renderMarkdown(words.slice(0, shown).join(' '))}} />
            </div>
          )}
        </div>
      </div>
      {!asked && (
        <div className="chat__replies chat-dock__starters">
          {STARTERS.map(s => <button key={s} className="chat__reply">{s}</button>)}
        </div>
      )}
      <div className="chat-dock__composer">
        <div className="composer">
          <div data-target="ask" style={{width: '100%', fontSize: 15, lineHeight: 1.5, minHeight: 26, padding: 2, fontFamily: 'var(--font-body)', whiteSpace: 'pre-wrap'}}>
            {draft || <span style={{color: 'var(--ink-faint)'}}>Ask about this lesson…</span>}
            {caret && <span style={{display: 'inline-block', width: 1.5, height: 18, background: 'var(--ink)', verticalAlign: -3, marginLeft: draft ? 1 : -0.5}} />}
          </div>
          <div className="chat-dock__send">
            <button className="btn btn--sm" disabled={asked ? shown < words.length : !draft.trim()}>{asked && shown < words.length ? '…' : 'Ask'}</button>
          </div>
        </div>
      </div>
    </aside>
  );
}
