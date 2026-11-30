import { useEffect, useState } from "react";
import { Confetti } from "../components/Chrome";
import { IconBolt, IconFlame, IconStar } from "../components/Icons";
import type { CompleteResponse } from "../lib/types";

interface Props {
  result: CompleteResponse;
  courseColor: string;
  onContinue: () => void;
}

export function ResultsScreen({ result, courseColor, onContinue }: Props) {
  const quiz = result.kind === "quiz";
  const [showConfetti, setShowConfetti] = useState(result.passed && !quiz);

  useEffect(() => {
    if (!showConfetti) return;
    const timer = window.setTimeout(() => setShowConfetti(false), 2600);
    return () => window.clearTimeout(timer);
  }, [showConfetti]);

  const heading = quiz
    ? result.passed ? "Quiz complete" : "Keep building"
    : !result.passed
    ? "Lesson incomplete"
    : result.perfect
      ? "Perfect lesson!"
      : result.crownEarned
        ? "Lesson complete!"
        : "Nice review!";

  const sub = quiz
    ? `${result.correctCount} of ${result.total} correct on the first try${result.dontKnowCount ? ` · ${result.dontKnowCount} knowledge gap${result.dontKnowCount === 1 ? "" : "s"}` : ""}.`
    : !result.passed
    ? `You got ${result.correctCount} of ${result.total} first try. Give it another go.`
    : result.perfect
      ? "Every answer right on the first try."
      : `${result.correctCount} of ${result.total} correct on the first try.`;

  return (
    <div className="results">
      {showConfetti && <Confetti colors={[courseColor, "var(--gold)", "var(--correct)", "#fff"]} />}
      <div className="results__inner">
        <div style={{ fontSize: 60 }}>{quiz ? "🧠" : result.passed ? (result.perfect ? "🏆" : "🎉") : "💪"}</div>
        <h1 className="results__title">{heading}</h1>
        <p className="muted">{sub}</p>

        <div className="tiles">
          {!quiz && (
            <div className="tile-stat" style={{ ["--tile-accent" as string]: "var(--gold)" }}>
              <div className="tile-stat__label"><IconBolt size={13} /> XP</div>
              <div className="tile-stat__value">+{result.xpAwarded}</div>
            </div>
          )}
          <div className="tile-stat" style={{ ["--tile-accent" as string]: courseColor }}>
            <div className="tile-stat__label">Score</div>
            <div className="tile-stat__value">{Math.round(result.score * 100)}%</div>
          </div>
          {!quiz && <div className="tile-stat" style={{ ["--tile-accent" as string]: "var(--flame)" }}>
            <div className="tile-stat__label">
              <IconFlame size={13} /> Streak
            </div>
            <div className="tile-stat__value">{result.progress.streak.current}</div>
          </div>}
        </div>

        {quiz && result.weakTags && result.weakTags.length > 0 && (
          <div className="notice notice--info" style={{ marginBottom: 16 }}>
            <span><strong>Review next:</strong> {result.weakTags.join(", ")}</span>
          </div>
        )}
        {quiz && result.reflectionNotes && result.reflectionNotes.length > 0 && (
          <div className="card" style={{ textAlign: "left", marginBottom: 20 }}>
            <div className="eyebrow" style={{ marginBottom: 8 }}>Your reasoning notes</div>
            {result.reflectionNotes.map((note, index) => <div key={index} className="faint" style={{ fontSize: 13, marginTop: index ? 6 : 0 }}>{note}</div>)}
          </div>
        )}

        {result.crownEarned && (
          <div className="notice notice--info" style={{ justifyContent: "center", marginBottom: 20 }}>
            <IconStar size={18} />
            Crown earned — the next lesson just unlocked.
          </div>
        )}

        <button className="btn btn--primary btn--lg" style={{ background: courseColor }} onClick={onContinue}>
          Continue
        </button>
      </div>
    </div>
  );
}
