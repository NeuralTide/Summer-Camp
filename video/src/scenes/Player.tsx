// The lesson player from packages/ui/src/screens/LessonPlayer.tsx and the
// multiple-choice exercise from components/exercises/Choice.tsx, stepped by
// the frame: reading page, then three questions, one of them missed.
import React, {useContext, useLayoutEffect, useMemo, useRef} from 'react';
import {IconCheck, IconCross, IconHeart, IconInfo, IconSparkle} from '../../../packages/ui/src/components/Icons';
import {renderMarkdown} from '../../../packages/ui/src/lib/markdown';
import {lesson} from '../data';
import {dockWidth, SourcedSummary, sourcedHtml, SourceViewer, TutorDock} from './Docks';
import {LayoutContext, ramp, S, since, story} from '../frame';

const KEYS = 'ABCDEFGH';
type Step = {index: number; start: number; ex?: (typeof story.exercises)[number]};

function stepAt(f: number): Step {
  const steps: Step[] = [{index: 0, start: S.notes}, ...story.exercises.map((ex, i) => ({index: i + 1, start: S[ex.scene as keyof typeof S], ex}))];
  return [...steps].reverse().find(s => f >= s.start)!;
}

export function PlayerScene({f}: {f: number}) {
  const step = stepAt(f);
  const ex = step.ex;
  const exercise = ex ? lesson.exercises[step.index - 1]! : null;
  const chosen = ex && f >= ex.chooseAt + 1 ? ex.pick : null;
  const verdict = ex && f >= ex.checkAt + 2 ? (ex.correct ? 'correct' : 'wrong') : null;
  const missed = story.exercises.filter(e => !e.correct && f >= e.checkAt + 2).length;
  const hearts = 5 - missed;
  const notesHtml = useMemo(() => sourcedHtml(renderMarkdown(lesson.notes)), []);
  const prose = useMemo(() => (notesHtml.match(/<p[ >]/g) ?? []).length, [notesHtml]);
  const body = useRef<HTMLDivElement>(null);

  // The reading page scrolls like a reader would, set from the frame.
  useLayoutEffect(() => {
    if (!body.current) return;
    body.current.scrollTop = step.index === 0 ? ramp(f, story.scroll.start, story.scroll.end, 0, story.scroll.to) : 0;
  });

  const label = step.index === 0 ? 'Next' : verdict ? 'Next' : 'Check';
  const disabled = step.index !== 0 && !verdict && chosen === null;
  const enter = since(f, S.notes);

  const layout = useContext(LayoutContext);
  const docks = {
    ['--dock-left' as string]: `${dockWidth(f, story.citation.openAt, story.citation.closeAt, layout.w)}px`,
    ['--dock-right' as string]: `${dockWidth(f, story.tutor.openAt, story.tutor.closeAt, layout.w)}px`,
  };

  return (
    <div style={{display: 'contents', ...docks}}>
    <div className="player" style={{opacity: ramp(f, S.notes, S.notes + 6, 0, 1), transform: `translateY(${ramp(f, S.notes, S.notes + 10, 14, 0)}px)`, ['--t' as string]: enter}}>
      <button className="chat-tab" aria-label="Ask about this lesson">
        <IconSparkle size={15} />
        <span>Ask</span>
      </button>

      <div className="player__top">
        <button className="btn btn--icon btn--ghost" aria-label="Close lesson"><IconCross size={18} /></button>
        <button className="btn btn--icon btn--ghost" aria-label="Report a problem with this lesson"><IconInfo size={17} /></button>
        <div className="progress-pills">
          {Array.from({length: lesson.exercises.length + 1}, (_, i) => (
            <span key={i} className="progress-pill" data-state={i < step.index ? 'done' : i === step.index ? 'current' : undefined} />
          ))}
        </div>
        <div className="btn btn--icon btn--ghost" style={{color: 'var(--flame)'}}>
          <IconHeart size={15} />
          <span className="tabular" style={{marginLeft: 4, fontSize: 13}}>{hearts}</span>
        </div>
      </div>

      <div className="player__body" ref={body}>
        <div className="player__inner" key={step.index} style={{opacity: ramp(f, step.start, step.start + 5, step.index ? 0 : 1, 1), transform: `translateX(${step.index ? ramp(f, step.start, step.start + 9, 18, 0) : 0}px)`}}>
          {step.index === 0 ? (
            <div className="article">
              <h1>{lesson.title}</h1>
              <div className="article__body" dangerouslySetInnerHTML={{__html: notesHtml}} />
              <SourcedSummary prose={prose} />
            </div>
          ) : exercise && ex ? (
            <div>
              <div className="exercise__prompt">{exercise.prompt}</div>
              <div className="choices" role="radiogroup" aria-label={exercise.prompt}>
                {exercise.choices.map((choice, i) => {
                  const selected = chosen === i;
                  const mark = verdict && (selected ? verdict : verdict === 'wrong' && choice === exercise.answer ? 'correct' : undefined);
                  return (
                    <button key={choice} className="choice" data-choice={i} data-selected={selected || undefined} data-verdict={mark || undefined} disabled={Boolean(verdict)}>
                      <span className="choice__key">{KEYS[i]}</span>
                      <span>{choice}</span>
                      {mark && <span style={{marginLeft: 'auto'}}>{mark === 'correct' ? <IconCheck size={18} /> : <IconCross size={18} />}</span>}
                    </button>
                  );
                })}
              </div>
            </div>
          ) : null}
        </div>
      </div>

      {verdict && exercise && ex && (
        <div className="verdict" data-verdict={verdict} style={{['--t' as string]: since(f, ex.checkAt + 2)}}>
          <div className="verdict__card">
            <div className="verdict__title">
              {verdict === 'correct' ? <IconCheck size={17} /> : <IconCross size={17} />}
              {verdict === 'correct' ? 'Correct!' : 'Not quite'}
            </div>
            <div className="verdict__detail">
              {verdict === 'correct' ? 'Correct!' : 'Not quite.'}
              {verdict === 'wrong' && <> <span className="verdict__answer">Answer: {exercise.answer}</span></>}
            </div>
            <div className="verdict__detail" style={{marginTop: 4}}>{exercise.explanation}</div>
          </div>
        </div>
      )}

      <div className="player__nav">
        <div className="player__nav-inner">
          <button className="btn btn--flat" disabled>Back</button>
          <button className={`btn btn--primary ${verdict ? (verdict === 'correct' ? 'btn--correct' : 'btn--wrong') : ''}`} disabled={disabled}>
            {label}
          </button>
        </div>
      </div>
    </div>
    {step.index === 0 && <SourceViewer f={f} />}
    {step.index === 0 && <TutorDock f={f} />}
    </div>
  );
}
