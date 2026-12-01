// The demo course, shaped the way the server hands it to the web app.
import raw from '../demo-data/courses/astronomy.json';
import type {CourseTree, LessonNode, Progress} from '../../packages/ui/src/lib/types';

type RawExercise = {id: string; prompt: string; choices: string[]; answer: string; explanation: string};
type RawLesson = {id: string; title: string; objective: string; kind: 'concept'; notes: string; exercises: RawExercise[]; authored: boolean};

const units = (raw.units as unknown as Array<{id: string; title: string; description: string; lessons: RawLesson[]}>);

export const course: CourseTree = {
  id: raw.id, slug: raw.slug, title: raw.title, topic: raw.topic, description: raw.description,
  level: 'intermediate', status: 'ready', color: raw.color, curation: 'auto',
  buildConfig: {maxUnits: 2, maxLessonsPerUnit: 3, maxSources: 0, maxExercisesPerLesson: 3, skipResearch: true},
  unitCount: units.length,
  lessonCount: units.reduce((n, u) => n + u.lessons.length, 0),
  authoredCount: units.reduce((n, u) => n + u.lessons.filter(l => l.authored).length, 0),
  researchNotes: '', sources: [], createdAt: raw.createdAt, updatedAt: raw.updatedAt,
  units: units.map(u => ({
    id: u.id, title: u.title, description: u.description,
    lessons: u.lessons.map(l => ({
      id: l.id, title: l.title, objective: l.objective, kind: l.kind, authored: l.authored,
      exerciseCount: l.exercises.length, hasNotes: true,
      blueprint: {} as CourseTree['units'][number]['lessons'][number]['blueprint'],
    })),
  })),
};

let globalIndex = 0;
export const nodes: LessonNode[] = units.flatMap((u, unitIndex) => u.lessons.map((l, lessonIndex) => ({
  lessonId: l.id, unitId: u.id, title: l.title, kind: l.kind, authored: l.authored,
  exerciseCount: l.exercises.length, state: globalIndex === 0 ? 'available' : 'locked',
  crowns: 0, bestScore: 0, unitIndex, lessonIndex, globalIndex: globalIndex++,
})));

export const lesson = units[0]!.lessons[0]!;

export const progress: Progress = {
  xp: 0, hearts: 5, maxHearts: 5, msToNextHeart: null,
  streak: {current: 0, longest: 0, lastStudyDay: null}, dailyGoalXp: 50, dailyXp: {},
  lessons: {}, courses: {}, dueByCourse: {},
};
