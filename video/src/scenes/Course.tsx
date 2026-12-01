// The course page from packages/ui/src/screens/CourseScreen.tsx. The path is
// the app's own FieldPath component; the header and rail are its markup.
import React from 'react';
import {FieldPath} from '../../../packages/ui/src/components/FieldPath';
import {Meter} from '../../../packages/ui/src/components/Chrome';
import {IconBolt, IconBook, IconFlame, IconInfo, IconTrash, IconTrophy} from '../../../packages/ui/src/components/Icons';
import {course, nodes, progress} from '../data';
import {S, since, story} from '../frame';

export function CourseScene({f}: {f: number}) {
  const open = f >= story.panelAt;
  return (
    <div className="page course-page">
      <div className="course-layout">
        <div className="course-main">
          <div className="card course-head">
            <div className="course-head__title">
              <strong>{course.title}</strong>
              <span className="faint" style={{fontSize: 12.5}}>
                {course.level} · {course.authoredCount}/{course.lessonCount} lessons
              </span>
            </div>
            <div className="course-head__tabs">
              <button className="tab-btn" aria-pressed="true"><IconBook size={16} />Path</button>
              <button className="tab-btn" aria-pressed="false"><IconInfo size={16} />About</button>
            </div>
          </div>

          <div className="stack" style={{['--t' as string]: open ? since(f, story.panelAt) : since(f, S.course)}}>
            <FieldPath course={course} nodes={nodes} currentLessonId={nodes[0]!.lessonId} onOpen={() => {}} openId={open ? nodes[0]!.lessonId : null} />
            <div style={{display: 'flex', justifyContent: 'center', padding: '10px 0 20px'}}>
              <button className="faint" style={{display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5}}>
                <IconTrash size={14} />
                Delete course
              </button>
            </div>
          </div>
        </div>

        <aside className="course-rail">
          <div className="card rail-card">
            <div className="eyebrow" style={{marginBottom: 12}}>Today</div>
            <div className="rail-stats">
              <div className="rail-stat" style={{color: 'var(--ink-faint)'}}>
                <IconFlame size={17} />
                <strong className="tabular">{progress.streak.current}</strong>
                <span>streak</span>
              </div>
              <div className="rail-stat" style={{color: 'var(--gold)'}}>
                <IconBolt size={17} />
                <strong className="tabular">{progress.xp}</strong>
                <span>total XP</span>
              </div>
            </div>
            <div style={{display: 'flex', alignItems: 'center', gap: 10, marginTop: 14}}>
              <Meter value={0} max={progress.dailyGoalXp} />
              <span className="tabular faint" style={{fontSize: 12, flex: 'none'}}>0/{progress.dailyGoalXp}</span>
            </div>
          </div>
          <div className="card rail-card">
            <div className="eyebrow" style={{marginBottom: 12}}>Mastery</div>
            <div style={{display: 'flex', alignItems: 'center', gap: 10}}>
              <Meter value={0} max={100} color="var(--gold)" />
              <span className="tabular faint" style={{fontSize: 12, flex: 'none'}}>0%</span>
            </div>
            <div className="faint" style={{fontSize: 12, marginTop: 8, display: 'flex', alignItems: 'center', gap: 5}}>
              <IconTrophy size={13} />0 / {course.lessonCount * 3} crowns
            </div>
          </div>
          <div className="card rail-card">
            <div className="eyebrow" style={{marginBottom: 10}}>Quiz</div>
            <p className="faint" style={{fontSize: 13, margin: '0 0 12px'}}>Test a lesson, unit, or the whole course. No hearts or crowns.</p>
            <button className="btn btn--primary btn--sm" style={{width: '100%'}}><IconTrophy size={15} /> Quiz me</button>
          </div>
        </aside>
      </div>
    </div>
  );
}
