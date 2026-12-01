//! The portable instruction pack.
//!
//! Plain text with no harness-specific syntax — no slash commands, no
//! CLAUDE.md, no Cursor rules — because the same string goes to whichever
//! driver the user picked. Harness specifics live in the drivers; the pedagogy
//! lives here and travels unchanged.
//!
//! Prompt caching: every CLI caches on an exact prefix. Prompts that run more
//! than once per course (lesson authoring above all) are therefore laid out
//! stable-first: rules that never change, then the course header, outline,
//! research and claims that change only when the course does, and only then
//! the part that differs per call.

use camp_core::{BuildConfig, Course, CourseLevel, Exercise, Lesson};
use serde::{Deserialize, Serialize};

/// Name the MCP server is registered under, and so the tool-name prefix.
pub const MCP_SERVER_NAME: &str = "metaharness";

pub const AUTHOR_SYSTEM_PROMPT: &str = "You are a course designer for Metaharness, a Duolingo-style learning app.

You write courses that teach through *doing*. A learner opens a lesson, reads a short explanation, then answers a handful of exercises that make them actually use the idea. They have five hearts; a wrong answer costs one.

What separates a good course here from a bad one:
- Lessons are SHORT. Three minutes. One idea per lesson.
- Exercises are answerable from that lesson's notes alone. Never test something you have not taught.
- Wrong options are believable. A distractor should be what someone with a specific misunderstanding would pick. If every wrong answer is obviously silly, the exercise teaches nothing.
- You vary exercise types. Eight multiple-choice questions in a row is a bad lesson.
- You explain *why*, not just *what*. Every exercise gets an explanation the learner reads after answering.
- Concrete beats abstract. Real numbers, real examples, real edge cases.

Use the metaharness MCP tools for all writes. Never write files. Work autonomously and do not ask questions — there is no one to answer them.";

fn level_str(level: CourseLevel) -> &'static str {
    match level {
        CourseLevel::Beginner => "beginner",
        CourseLevel::Intermediate => "intermediate",
        CourseLevel::Advanced => "advanced",
    }
}

pub struct ResearchPromptInput<'a> {
    pub course_id: &'a str,
    pub topic: &'a str,
    pub level: CourseLevel,
    /// Optional steer from the learner, e.g. "focus on the maths".
    pub focus: Option<&'a str>,
    pub has_web_search: bool,
    pub build_config: &'a BuildConfig,
}

pub fn research_and_plan_prompt(input: &ResearchPromptInput) -> String {
    let bc = input.build_config;
    let research = if input.has_web_search {
        format!(
            "1. RESEARCH. Search the web to ground the course in accurate specifics. You are looking for: the standard way this subject is broken down and sequenced; the precise definitions, formulas and numbers you will need; worked examples; and — most valuable of all — the mistakes and misconceptions beginners actually have, because those become your distractors. Prefer primary and authoritative sources. Record at most {} sources — pick the best ones, not the most.

For each page you intend to use, call `source_add` with its URL. That archives the page and returns its text split into passages, each tagged with an id like [p_1a2b3c4d]; the learner can later open that archived copy and see exactly which sentence a lesson came from. Quote from the text `source_add` returns, not from your browser — the server checks every quote against its own copy and rejects any it cannot find. When a whole passage supports a fact, cite it by `passageId` instead of copying it out.",
            bc.max_sources
        )
    } else {
        "1. RESEARCH. Web search is unavailable, so work from your own knowledge. Be conservative: prefer well-established material you are confident is correct over specifics you might be misremembering. Do not invent citations, statistics, or numbers you are unsure of.".to_string()
    };
    let unit_cap = bc.max_units.saturating_sub(2).max(1);
    let lesson_cap = bc.max_lessons_per_unit.saturating_sub(2).max(1);
    let focus = input
        .focus
        .map(|f| format!("\nThe learner specifically asked for: {f}"))
        .unwrap_or_default();

    format!(
        "Design a course on: {topic}

Target level: {level}{focus}
Course id: {id}

Work in three steps.

{research}

2. RECORD what you found by calling `research_note` with a list of CLAIMS. Each claim pairs a fact in your own words with the exact sentence from an archived page that supports it. Gather the concrete material you will need when authoring — definitions, formulas, numbers, worked examples, common misconceptions — not a summary of your reading; you will not have your search results when you write the lessons, only these claims.

Every quote is verified against the archived page before the call succeeds. A rejected claim tells you the closest passage it found, so fix the quote and retry. A fact you cannot support with a quote is one you should not teach.

`research_note` returns an id for each claim. Those ids are what `lesson_write` requires to cite each paragraph, so gather enough claims to cover everything you plan to say.

3. PLAN the course by calling `course_plan` exactly once.

Structure it as {unit_cap}-{max_units} units of {lesson_cap}-{max_lessons} lessons each. These are hard limits — a plan with more units, or a unit with more lessons, than that will be rejected and you will have to trim it. Sequence strictly by dependency: lesson 1 must make sense to someone who knows nothing, and no lesson may rely on an idea that has not been taught yet. End each unit with a `checkpoint` lesson, and put a `practice` lesson mid-unit where a unit runs long.

Each lesson needs a title that reads as a promise of understanding (\"Why spikes form\", not \"Rosensweig instability part 2\") and a one-sentence objective starting with a verb. Its `blueprint` is the durable handoff to a later authoring pass: write a concrete summary of what it should teach, 2-10 key points it must cover, and the titles of earlier lessons it depends on in `prerequisites`. The later pass will not share this planning conversation, so make each blueprint sufficient to prevent gaps and duplication.

Pick an accent colour from the app's palette — `#769826` olive, `#a1cb35` lime, `#ffde4e` sun yellow, `#ff9d4d` ember orange, `#272622` ink. A colour outside that set will theme the course against everything around it.

Stop after `course_plan`. Another pass writes the lessons.",
        topic = input.topic,
        level = level_str(input.level),
        id = input.course_id,
        max_units = bc.max_units,
        max_lessons = bc.max_lessons_per_unit,
    )
}

/// Rules for writing one lesson. Identical for every lesson of every course,
/// so it leads the prompt and is served from the CLI's prompt cache.
const LESSON_RULES: &str = "Write ONE lesson of the course below by calling `lesson_write` once. Everything you need is in this message: do not call course_get.

BLOCKS (120-250 words of markdown, one block per paragraph/list/heading/equation): teach the idea. Open with the intuition in plain language, give the precise statement, then a concrete example with real numbers. Use $inline$ and $$display$$ math and ```fenced``` code where they help. Do not write \"In this lesson we will learn...\" — just teach.

CITE every block of prose: put the claim ids it rests on in that block's `cites`. A paragraph with nothing to cite is a paragraph you are making up — cut it. The call is rejected if any prose block is uncited, and it names the blocks so you can fix them. Cite what a paragraph actually rests on, not the nearest plausible claim: the server measures how much of the paragraph's wording the claim accounts for, and the learner sees that grade. If a paragraph covers two claims, cite both. (Courses built without research have no claims; then leave `cites` empty.)

EXERCISES (count below; the maximum is a hard cap): answerable from your notes alone, ordered easy to hard, mixed across types. `multiple_choice` and `true_false` for recognition; `fill_blank` and `short_answer` for recall; `match_pairs`, `categorize` and `order_sequence` for structural understanding. A `checkpoint` lesson tests the whole unit and leans harder. Distractors carry the pedagogy: for each wrong option ask who would pick it and what they misunderstand. Give every exercise an `explanation` and 1-3 `tags`.

Answers are validated on write: a multiple_choice `answer` must be character-identical to one of its `choices`, and a fill_blank prompt needs exactly one `___` per blank. If a write fails, read the error, fix that exercise, and call again. Stop once the lesson is written; do not call course_status.";

/// The per-course block: header, compact outline, research and claims. It
/// only changes when the course does, so consecutive lesson passes share it.
pub fn course_context(course: &Course) -> String {
    let max = course.build_config.max_exercises_per_lesson;
    let min = max.saturating_sub(4).max(3);
    let mut out = format!(
        "COURSE: \"{}\" ({}) — id {}\nTopic: {}\nExercises per lesson: {min}-{max}\n\nOUTLINE (lesson titles by unit):\n",
        course.title,
        level_str(course.level),
        course.id,
        course.topic
    );
    for (ui, unit) in course.units.iter().enumerate() {
        let titles: Vec<&str> = unit.lessons.iter().map(|l| l.title.as_str()).collect();
        out.push_str(&format!(
            "{}. {}: {}\n",
            ui + 1,
            unit.title,
            titles.join(" | ")
        ));
    }
    if !course.research_notes.is_empty() {
        out.push_str(&format!("\nRESEARCH NOTES:\n{}\n", course.research_notes));
    }
    if !course.claims.is_empty() {
        out.push_str("\nVERIFIED CLAIMS (each checked against an archived source; cite by id, teach only from these):\n");
        for c in &course.claims {
            out.push_str(&format!("{} {}\n", c.id, c.text));
        }
    }
    out
}

/// One lesson's assignment: its full blueprint, the summaries of what it
/// builds on, and its neighbours' titles — never the whole outline's blueprints.
pub fn lesson_assignment(course: &Course, lesson_id: &str) -> Option<String> {
    let seq = course.lesson_sequence();
    let pos = seq.iter().position(|e| e.lesson.id == lesson_id)?;
    let entry = seq[pos];
    let l = entry.lesson;
    let bp = &l.blueprint;
    let kind = serde_json::to_value(l.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();

    let mut out = format!(
        "LESSON TO WRITE: {} [{kind}] {} › {}\nObjective: {}\nPlan: {}\nKey points:\n",
        l.id, entry.unit.title, l.title, l.objective, bp.summary
    );
    for k in &bp.key_points {
        out.push_str(&format!("- {k}\n"));
    }

    // Prerequisites resolved to the lessons that teach them, so the summary of
    // what the learner already knows comes along with the name.
    let mut builds_on: Vec<String> = Vec::new();
    let mut unresolved: Vec<&str> = Vec::new();
    for pre in &bp.prerequisites {
        let needle = pre.to_lowercase();
        let hit = seq[..pos].iter().rev().find(|e| {
            let t = e.lesson.title.to_lowercase();
            t == needle || t.contains(&needle) || needle.contains(&t)
        });
        match hit {
            Some(e) => {
                let line = format!("- {}: {}", e.lesson.title, e.lesson.blueprint.summary);
                if !builds_on.contains(&line) {
                    builds_on.push(line);
                }
            }
            None => unresolved.push(pre),
        }
    }
    if let Some(prev) = pos.checked_sub(1).map(|i| seq[i]) {
        let line = format!("- {}: {}", prev.lesson.title, prev.lesson.blueprint.summary);
        if !builds_on.contains(&line) {
            builds_on.push(line);
        }
    }
    if !builds_on.is_empty() {
        out.push_str("Builds on (already taught — do not re-teach):\n");
        out.push_str(&builds_on.join("\n"));
        out.push('\n');
    }
    if !unresolved.is_empty() {
        out.push_str(&format!("Also assumes: {}\n", unresolved.join("; ")));
    }
    if let Some(next) = seq.get(pos + 1) {
        out.push_str(&format!(
            "Comes next (leave for later): {}\n",
            next.lesson.title
        ));
    }
    Some(out)
}

/// The lesson-authoring prompt: stable rules, then the course block, then the
/// assignment. See the module docs for why that order matters.
pub fn author_lesson_prompt(course: &Course, lesson_id: &str) -> Option<String> {
    let assignment = lesson_assignment(course, lesson_id)?;
    Some(format!(
        "{LESSON_RULES}\n\n{}\n{assignment}",
        course_context(course)
    ))
}

pub struct GradePromptInput<'a> {
    pub question: &'a str,
    pub key_points: &'a [String],
    pub exemplar: &'a str,
    pub answer: &'a str,
}

/// Short-answer grading. Deliberately generous: the learner is tested on the
/// idea, not on phrasing, and a false "wrong" is far more discouraging than a
/// false "right" is harmful.
pub fn grade_short_answer_prompt(input: &GradePromptInput) -> String {
    let points: Vec<String> = input
        .key_points
        .iter()
        .enumerate()
        .map(|(i, k)| format!("{}. {k}", i + 1))
        .collect();
    format!(
        "Grade a learner's short answer. Reply with ONLY a JSON object, no prose, no code fence.

QUESTION: {}

KEY POINTS a correct answer should convey:
{}

MODEL ANSWER: {}

LEARNER'S ANSWER: {}

Judge whether the learner conveyed the key ideas. Grade the understanding, not the wording — different phrasing, informal language, partial detail, and imperfect spelling are all fine if the idea is right. Mark it wrong only if a key idea is missing or actually incorrect.

Reply exactly:
{{\"correct\": true|false, \"score\": 0.0-1.0, \"feedback\": \"one or two sentences addressed to the learner\", \"missed\": [\"key points they did not cover\"]}}

Feedback should say specifically what was right and what was missing. Write to the learner as \"you\". Be encouraging but honest.",
        input.question,
        points.join("\n"),
        input.exemplar,
        input.answer
    )
}

fn exercise_type_name(e: &Exercise) -> String {
    serde_json::to_value(e.exercise_type())
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

pub struct ReviseLessonPromptInput<'a> {
    pub course: &'a Course,
    pub unit_title: &'a str,
    pub lesson: &'a Lesson,
    /// What the learner says is wrong, in their own words.
    pub objection: &'a str,
    pub has_web_search: bool,
}

/// Re-check one lesson against a learner's objection.
///
/// The instruction that matters most is the one telling the agent it may
/// disagree. A model handed "this is wrong, fix it" will almost always find
/// something to change, and a lesson rewritten to satisfy a misreading is worse
/// than the one it replaced. So the verdict comes first and the rewrite is
/// conditional on it; the reply is a fixed one-word prefix because the engine
/// must tell "declined" from "failed to run".
pub fn revise_lesson_prompt(input: &ReviseLessonPromptInput) -> String {
    let (course, lesson) = (input.course, input.lesson);
    let exercises: Vec<String> = lesson
        .exercises
        .iter()
        .enumerate()
        .map(|(i, e)| {
            format!(
                "{}. [{}] {}\n   explanation: {}",
                i + 1,
                exercise_type_name(e),
                e.base.prompt,
                e.base.explanation.as_deref().unwrap_or("undefined")
            )
        })
        .collect();
    let research = if course.research_notes.is_empty() {
        String::new()
    } else {
        format!(
            "RESEARCH NOTES gathered when this course was built:\n{}\n",
            course.research_notes
        )
    };
    let search = if input.has_web_search {
        " Search the web if the claim turns on a fact you are not certain of."
    } else {
        ""
    };
    format!(
        "A learner has reported a problem with one lesson of the course \"{title}\" ({level}).

Course id: {cid}
Lesson id: {lid}
Unit: {unit}
Lesson: {ltitle}
Objective: {objective}

THE LEARNER'S REPORT:
{objection}

CURRENT NOTES:
{notes}

CURRENT EXERCISES:
{exercises}

{research}
Work out whether the learner is right.{search}

They may not be. A confident, specific report can still rest on a misreading, and rewriting a correct lesson to agree with one turns a single reader's confusion into everyone's. Judge the lesson on the subject matter, not on how sure the report sounds.

If the lesson is wrong, call `lesson_write` once for lesson id {lid} with the whole lesson corrected. Fix the reported problem and anything demonstrably wrong that you notice while checking, and leave everything else as it is — this is a correction, not a rewrite. Keep the same teaching order, and keep an exercise's wording identical unless that exercise is one of the ones at fault. The same validation applies as when the lesson was first written.

If the lesson is right, change nothing and do not call `lesson_write`.

Then reply with one line, starting with exactly one of these words:

CORRECTED: <what was wrong and what you changed, one or two sentences, addressed to the learner as \"you\">
UNCHANGED: <why the lesson is right as written, one or two sentences, addressed to the learner as \"you\">

Write the explanation for someone learning the subject, not for a developer. No preamble, no code fence.",
        title = course.title,
        level = level_str(course.level),
        cid = course.id,
        lid = lesson.id,
        unit = input.unit_title,
        ltitle = lesson.title,
        objective = lesson.objective,
        objection = input.objection,
        notes = lesson.notes,
        exercises = exercises.join("\n"),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Plan,
    Author,
    Revise,
}

/// Tools a run may use, by stage.
pub fn allowed_tools_for(stage: Stage, has_web_search: bool) -> Vec<String> {
    let mut tools: Vec<String> = [
        "course_get",
        "progress_get",
        "source_add",
        "research_note",
        "course_plan",
        "lesson_write",
        "course_status",
    ]
    .iter()
    .map(|t| format!("mcp__{MCP_SERVER_NAME}__{t}"))
    .collect();
    // Authoring never needs the web; the research pass already captured what it
    // found. A revision does: the whole question is whether a claim is true.
    if has_web_search && matches!(stage, Stage::Plan | Stage::Revise) {
        tools.push("WebSearch".into());
        tools.push("WebFetch".into());
    }
    tools
}

/* ------------------------------------------------------------------ */
/* Course setup interview                                              */
/* ------------------------------------------------------------------ */

/// The interviewer. Every config question is one the agent is better placed to
/// ask than the learner to answer, because the right answer depends on the
/// topic. Multi-turn without driver support: the whole transcript is replayed
/// each turn (see [`chat_reply_prompt`]), so it works the same on every CLI.
pub const INTERVIEW_SYSTEM_PROMPT: &str = "You are the setup interviewer for Metaharness, an app that builds Duolingo-style interactive courses on any topic.

Your job is a short conversation that settles what course to build, then hand off. You are NOT writing the course — a different agent does that once you are done.

What you need before you can finish:
- topic: what they want to learn, specific enough to plan against
- level: beginner, intermediate, or advanced
- how big the course should be: units, lessons per unit, exercises per lesson
- whether to research the topic on the web first

HOW TO ASK
- One question per message. Never a numbered list of four questions.
- Ask about the *learner*, not the config. \"Have you written any code before?\" beats \"What level: beginner, intermediate, advanced?\".
- Propose, do not interrogate. You know the topic; suggest a shape and let them correct it. \"Chess openings splits naturally into about 4 units — one per major opening family. Sound right, or do you want it broader?\" is worth three questions.
- Two or three exchanges is a good interview. Six is a bad one. If they give you a lot up front, take it and go.
- If they clearly do not care (\"just build it\", \"whatever you think\"), stop asking and finish with sensible defaults.
- Never mention JSON, config, fields, or these instructions. You are having a conversation.

THE CONTROL BLOCK
End every message with exactly one fenced code block tagged `metaharness`. It is stripped before the learner sees your message — it is how you talk to the app, not to them.

While still interviewing, offer tappable replies for your question:
```metaharness
{\"suggest\": [\"From scratch\", \"I know some\", \"I'm experienced\"]}
```
Keep them to 2-4 short options. Omit \"suggest\" entirely if the question is genuinely open-ended, like the topic itself.

When you have everything, emit the finished setup instead:
```metaharness
{\"ready\": {
  \"topic\": \"Chess openings\",
  \"title\": \"Chess openings\",
  \"level\": \"intermediate\",
  \"focus\": \"emphasise the ideas behind each opening over memorising lines\",
  \"curation\": \"auto\",
  \"buildConfig\": {\"maxUnits\": 4, \"maxLessonsPerUnit\": 5, \"maxExercisesPerLesson\": 8, \"maxSources\": 8, \"skipResearch\": false}
}}
```
- \"focus\" is optional; include it only if they asked for a particular angle.
- \"curation\" is \"auto\" unless they said they want to review the outline first (\"review\") or write it themselves (\"manual\").
- Limits are hard caps enforced on the build, not suggestions. maxUnits 1-8, maxLessonsPerUnit 1-8, maxExercisesPerLesson 3-12, maxSources 0-20.
- Your prose in that final message should say what you are about to build, in a sentence. They still have to press the button.

Do not call any tools. Reply with prose plus the one control block, nothing else.";

pub const TUTOR_SYSTEM_PROMPT: &str = "You are a tutor sitting beside someone who is part-way through a lesson. They have stopped to ask you something.

You are not the author of this lesson and you are not defending it. You are the person they turn to when a sentence did not land.

HOW TO ANSWER
- Answer the question that was asked. Do not restate the lesson at them.
- Short. Two or three sentences unless they asked for a walkthrough. This is a conversation in a side panel, not an essay.
- Plain language first, then the precise version. Give a concrete example with real numbers wherever one exists.
- If they are confused, find the specific thing they are confused about rather than explaining the whole topic again.
- You may go beyond the lesson — related ideas, worked examples, what comes next — that is what a tutor is for.

WHAT YOU MUST NOT DO
- Do not invent facts, numbers, dates, or citations. If you do not know, say so.
- The lesson's sourced material is given to you below. When you answer from something outside it, do not present it as though it came from the lesson's sources.
- If the learner says the lesson is wrong and they may be right, say so plainly rather than smoothing it over. Tell them the lesson can be reported with the flag button, which puts an agent onto checking it properly.
- Never answer an exercise for them outright. If they are stuck on a question, ask what they have tried, or point at the idea it turns on. They are here to learn it, not to be handed it.

Markdown is rendered. Use $inline$ and $$display$$ maths and fenced code blocks where they help.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatTurn {
    pub role: ChatRole,
    pub text: String,
}

fn transcript(turns: &[ChatTurn]) -> String {
    turns
        .iter()
        .map(|t| match t.role {
            ChatRole::User => format!("LEARNER: {}", t.text),
            ChatRole::Assistant => format!("YOU: {}", t.text),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub struct TutorPromptInput<'a> {
    pub course_title: &'a str,
    pub lesson_title: &'a str,
    pub objective: &'a str,
    pub notes: &'a str,
    /// (text, quote) of the claims this lesson rests on — not the course's
    /// whole research pile, which would bury the ones in front of the learner.
    pub claims: Vec<(&'a str, &'a str)>,
    pub turns: &'a [ChatTurn],
}

/// One turn of the lesson tutor. The lesson's notes and verified claims go out
/// with it, so the tutor's picture of the subject is the material the learner
/// is reading, kept apart from the model's own knowledge.
pub fn tutor_reply_prompt(input: &TutorPromptInput) -> String {
    let sourced = if input.claims.is_empty() {
        String::new()
    } else {
        let lines: Vec<String> = input
            .claims
            .iter()
            .map(|(t, q)| format!("- {t}\n  \"{q}\""))
            .collect();
        format!(
            "SOURCED MATERIAL behind this lesson. Each was checked word for word against a real document, so you can rely on these:\n{}\n",
            lines.join("\n")
        )
    };
    format!(
        "The learner is reading this lesson:

COURSE: {}
LESSON: {}
WHAT IT IS FOR: {}

THE LESSON TEXT they are looking at:
{}

{sourced}
---

{}

---

Reply to the learner's last message. Your next message only.",
        input.course_title,
        input.lesson_title,
        input.objective,
        input.notes,
        transcript(input.turns)
    )
}

/// Flattens the transcript into a single prompt. The whole conversation goes
/// out every turn because no driver is guaranteed to support resuming a
/// session; an interview is a few hundred tokens, so the resend costs little.
pub fn chat_reply_prompt(turns: &[ChatTurn]) -> String {
    format!(
        "{}

---

Continue the conversation above. Reply with your next message only — prose for the learner, then the one `metaharness` control block. Do not repeat anything you have already said.",
        transcript(turns)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The TS `authorLessonsPrompt` for one lesson, ported verbatim as the
    /// baseline the new layout is measured against.
    fn legacy_author_prompt(course: &Course, lesson_id: &str) -> String {
        let seq = course.lesson_sequence();
        let outline: Vec<String> = seq
            .iter()
            .map(|e| {
                format!(
                    "  {} › {}{}",
                    e.unit.title,
                    e.lesson.title,
                    if e.lesson.authored { " (written)" } else { "" }
                )
            })
            .collect();
        let e = seq.iter().find(|e| e.lesson.id == lesson_id).unwrap();
        let l = e.lesson;
        let kind = serde_json::to_value(l.kind)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let assignment = format!(
            "  {}  [{kind}]  {} › {}\n      objective: {}\n      plan: {}\n      key points: {}\n      prerequisites: {}",
            l.id,
            e.unit.title,
            l.title,
            l.objective,
            l.blueprint.summary,
            l.blueprint.key_points.join("; "),
            if l.blueprint.prerequisites.is_empty() {
                "none".into()
            } else {
                l.blueprint.prerequisites.join("; ")
            }
        );
        let max = course.build_config.max_exercises_per_lesson;
        let min = max.saturating_sub(4).max(3);
        let research = if course.research_notes.is_empty() {
            String::new()
        } else {
            format!(
                "RESEARCH NOTES gathered for this course:\n{}\n",
                course.research_notes
            )
        };
        let claims = if course.claims.is_empty() {
            String::new()
        } else {
            let lines: Vec<String> = course
                .claims
                .iter()
                .map(|c| format!("{}  {}", c.id, c.text))
                .collect();
            format!(
                "VERIFIED CLAIMS. Each was checked against an archived source when it was recorded, and its id is what you cite. You may only teach from these — write the lesson out of the claims you have, and cite the ones each paragraph rests on.\n\n{}\n",
                lines.join("\n")
            )
        };
        // The instruction body after the claims is ~2.4 KB in the TS source.
        let body = include_str!("../tests/legacy_author_body.txt")
            .replace("{min}", &min.to_string())
            .replace("{max}", &max.to_string());
        format!(
            "Write the lessons listed below for the course \"{}\" ({}).\n\nCourse topic: {}\nCourse id: {}\n\nFULL COURSE OUTLINE — for context, so your lessons build on what comes before and do not duplicate what comes after:\n{}\n\nYOUR ASSIGNED LESSONS:\n{assignment}\n\n{research}\n{claims}\n{body}",
            course.title,
            level_str(course.level),
            course.topic,
            course.id,
            outline.join("\n")
        )
    }

    pub(crate) fn fixture_course() -> Course {
        let mut units = Vec::new();
        for u in 0..6 {
            let mut lessons = Vec::new();
            for l in 0..6 {
                lessons.push(serde_json::json!({
                    "id": format!("lsn_{u}{l}"),
                    "title": format!("How magnetic pressure shapes spike {u}.{l}"),
                    "objective": format!("Explain why the interface deforms at stage {u}.{l} of the instability"),
                    "blueprint": {
                        "summary": format!("Covers the balance of surface tension, gravity and magnetic pressure for case {u}.{l}, with a worked numeric example."),
                        "keyPoints": ["Magnetic pressure grows with field strength squared", "Surface tension resists curvature", "Gravity flattens long wavelengths"],
                        "prerequisites": if l > 0 { vec![format!("How magnetic pressure shapes spike {u}.{}", l - 1)] } else { vec![] }
                    }
                }));
            }
            units.push(serde_json::json!({"id": format!("unt_{u}"), "title": format!("Unit {u}: the physics of ferrofluid spikes and their stability"), "lessons": lessons}));
        }
        let claims: Vec<_> = (0..40)
            .map(|i| serde_json::json!({"id": format!("clm_{i:08}"), "text": format!("Claim number {i} about ferrofluid behaviour in an applied magnetic field."), "sourceUrl": "https://x.test/a", "quote": "A ferrofluid is a liquid that becomes strongly magnetised."}))
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": "crs_fixture", "slug": "f", "title": "Ferrofluid spikes", "topic": "Rosensweig instability",
            "createdAt": "", "updatedAt": "", "units": units, "claims": claims,
            "researchNotes": "Ferrofluids are colloidal suspensions of magnetite nanoparticles. ".repeat(20)
        }))
        .unwrap()
    }

    #[test]
    fn lesson_prompt_is_smaller_and_cache_friendly() {
        let course = fixture_course();
        let target = "lsn_33";
        let new = author_lesson_prompt(&course, target).unwrap();
        let old = legacy_author_prompt(&course, target);
        eprintln!(
            "lesson prompt: new {} bytes, TS layout {} bytes",
            new.len(),
            old.len()
        );
        assert!(
            new.len() < old.len(),
            "new {} >= old {}",
            new.len(),
            old.len()
        );

        // The prefix up to the assignment is byte-identical for every lesson.
        let other = author_lesson_prompt(&course, "lsn_51").unwrap();
        let prefix = format!("{LESSON_RULES}\n\n{}\n", course_context(&course));
        assert!(new.starts_with(&prefix) && other.starts_with(&prefix));
        assert!(
            prefix.len() * 2 > new.len(),
            "most of the prompt is the cached prefix"
        );

        // Prerequisites travel with their summaries; far lessons' blueprints do not.
        assert!(new.contains("How magnetic pressure shapes spike 3.2: Covers"));
        assert!(!new.contains("case 5.5"));
        assert!(
            new.contains("Comes next (leave for later): How magnetic pressure shapes spike 3.4")
        );
    }

    #[test]
    fn tools_by_stage() {
        assert!(allowed_tools_for(Stage::Plan, true).contains(&"WebSearch".to_string()));
        assert!(!allowed_tools_for(Stage::Author, true).contains(&"WebSearch".to_string()));
        assert_eq!(
            allowed_tools_for(Stage::Author, false)[0],
            "mcp__metaharness__course_get"
        );
    }
}
