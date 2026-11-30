use camp_core::time::{self, Instant};
use camp_core::{Course, Progress, SrsCard};
use camp_graph::mastery::{DUE_RETENTION, MASTERED};
use camp_graph::{ConceptKind, ConceptMatcher, EdgeKind, Export, FactKind, Graph, GraphError, SourceRole, estimate_tokens, migrate};
use serde_json::json;

fn at(s: &str) -> Instant {
    time::parse(s)
}

fn t0() -> Instant {
    at("2026-03-01T09:00:00.000Z")
}

fn days(n: f64) -> Instant {
    time::from_millis(t0().timestamp_millis() + (n * 86_400_000.0) as i64)
}

fn mc(id: &str, tags: &[&str]) -> serde_json::Value {
    json!({ "id": id, "type": "true_false", "prompt": format!("Q {id}"), "answer": true, "tags": tags })
}

fn lesson(id: &str, title: &str, prereqs: &[&str], key_points: &[&str], exercises: Vec<serde_json::Value>) -> serde_json::Value {
    json!({
        "id": id, "title": title, "objective": format!("Understand {title}"), "authored": true,
        "blueprint": { "summary": "", "keyPoints": key_points, "prerequisites": prereqs },
        "exercises": exercises,
    })
}

fn course(id: &str, title: &str, units: Vec<serde_json::Value>) -> Course {
    serde_json::from_value(json!({
        "id": id, "slug": id, "title": title, "topic": title, "description": format!("All about {title}"),
        "units": units, "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
    }))
    .expect("fixture course parses")
}

/// Redox basics (electron transfer, oxidation numbers) then batteries.
fn chemistry() -> Course {
    course(
        "crs_chem",
        "Electrochemistry",
        vec![
            json!({ "id": "u1", "title": "Redox basics", "lessons": [
                lesson("l1", "Electron transfer", &[], &[], vec![
                    mc("e1", &["oxidation", "reduction"]),
                    mc("e2", &["Oxidizing agents", "definitions"]),
                ]),
                lesson("l2", "Oxidation numbers", &["oxidation"],
                    &["Assigning oxidation states", "The sum of oxidation numbers in a neutral compound is always zero"],
                    vec![mc("e3", &["oxidation-numbers"]), mc("e4", &["calculation"])]),
            ]}),
            json!({ "id": "u2", "title": "Batteries", "lessons": [
                lesson("l3", "Galvanic cells", &["Oxidation Numbers"], &[], vec![
                    mc("e5", &["salt-bridge", "oxidizing-agent"]),
                ]),
            ]}),
        ],
    )
}

/// Overlaps chemistry on "oxidizing agent".
fn corrosion() -> Course {
    course(
        "crs_rust",
        "Corrosion",
        vec![json!({ "id": "v1", "title": "Rust", "lessons": [
            lesson("m1", "Why iron rusts", &[], &[], vec![mc("f1", &["The Oxidizing Agent", "iron oxide"])]),
        ]})],
    )
}

fn graph_with_courses() -> Graph {
    let mut g = Graph::open_in_memory().unwrap();
    g.ingest_course(&chemistry(), t0()).unwrap();
    g.ingest_course(&corrosion(), t0()).unwrap();
    g
}

fn id(g: &Graph, name: &str) -> i64 {
    g.find_concept(name).unwrap().unwrap_or_else(|| panic!("no concept {name}"))
}

fn has_edge(g: &Graph, src: &str, dst: &str, kind: EdgeKind) -> bool {
    let (s, d) = (id(g, src), id(g, dst));
    g.edges().unwrap().iter().any(|e| e.src == s && e.dst == d && e.kind == kind)
}

fn progress_with(cards: &[(&str, &str, &str, &[f64])]) -> Progress {
    let mut p = Progress::empty(t0());
    for (course, lesson, exercise, scores) in cards {
        let mut card = SrsCard::new(exercise, course, lesson, t0());
        for (i, s) in scores.iter().enumerate() {
            card = card.review(*s, days(i as f64));
        }
        p.cards.insert(exercise.to_string(), card);
    }
    p
}

#[test]
fn course_ingestion_builds_and_merges() {
    let g = graph_with_courses();

    // Tag variants across both courses merge into one concept with three sources.
    let agent = g.concept(id(&g, "oxidizing agent")).unwrap().unwrap();
    assert_eq!(agent.name, "Oxidizing agents");
    let tag_sources: Vec<_> = agent.sources.iter().filter(|s| s.role == SourceRole::Tag).map(|s| (s.course_id.as_str(), s.exercise_id.as_str())).collect();
    assert_eq!(tag_sources, vec![("crs_chem", "e2"), ("crs_chem", "e5"), ("crs_rust", "f1")]);

    // Generic tags are not concepts.
    assert!(g.find_concept("definitions").unwrap().is_none());
    assert!(g.find_concept("calculation").unwrap().is_none());

    // Titles are topics; the blueprint prerequisite "Oxidation Numbers" is the lesson node.
    assert_eq!(g.concept(id(&g, "Oxidation numbers")).unwrap().unwrap().kind, ConceptKind::Topic);
    assert_eq!(g.concept(id(&g, "oxidation")).unwrap().unwrap().kind, ConceptKind::Concept);
    assert_eq!(id(&g, "oxidation-numbers"), id(&g, "Oxidation numbers"));

    assert!(has_edge(&g, "oxidation", "Oxidation numbers", EdgeKind::PrerequisiteOf));
    assert!(has_edge(&g, "Oxidation numbers", "Galvanic cells", EdgeKind::PrerequisiteOf));
    assert!(has_edge(&g, "Electron transfer", "Oxidation numbers", EdgeKind::PrerequisiteOf));
    assert!(has_edge(&g, "salt bridge", "Galvanic cells", EdgeKind::PartOf));
    assert!(has_edge(&g, "Galvanic cells", "Batteries", EdgeKind::PartOf));
    assert!(has_edge(&g, "Batteries", "Electrochemistry", EdgeKind::PartOf));
    assert!(has_edge(&g, "Assigning oxidation states", "Oxidation numbers", EdgeKind::PartOf));
    // A long key point is description, not a node.
    assert!(g.find_concept("The sum of oxidation numbers in a neutral compound is always zero").unwrap().is_none());
    assert!(g.concept(id(&g, "Oxidation numbers")).unwrap().unwrap().description.contains("always zero"));
    // Co-tags are related, stored once.
    let (o, r) = (id(&g, "oxidation"), id(&g, "reduction"));
    assert_eq!(g.edges().unwrap().iter().filter(|e| e.kind == EdgeKind::RelatedTo && [e.src, e.dst] == [o.min(r), o.max(r)]).count(), 1);
}

#[test]
fn course_ingestion_is_idempotent() {
    let mut g = graph_with_courses();
    let (concepts, edges) = (g.concepts().unwrap(), g.edges().unwrap());
    let report = g.ingest_course(&chemistry(), days(1.0)).unwrap();
    assert!(report.concepts > 0 && report.edges > 0);
    assert_eq!(g.concepts().unwrap(), concepts);
    assert_eq!(g.edges().unwrap(), edges);
}

#[test]
fn progress_replay_agrees_with_srs() {
    let mut g = graph_with_courses();
    let progress = progress_with(&[("crs_chem", "l2", "e3", &[1.0, 1.0, 1.0]), ("crs_chem", "l1", "e1", &[0.2, 0.0])]);
    let report = g.ingest_progress(&progress, &[chemistry(), corrosion()], days(3.0)).unwrap();
    assert_eq!((report.evidence, report.skipped), (2, 0));

    // e3's only concept is the lesson itself, so the concept falls due exactly when the card does.
    let card = &progress.cards["e3"];
    let v = g.concept_view(id(&g, "Oxidation numbers"), days(3.0)).unwrap().unwrap();
    assert_eq!(v.next_review.as_deref(), Some(card.due_at.as_str()));
    assert_eq!(v.interval_days, card.interval_days);
    assert_eq!(v.evidence_count, 1);
    assert!(v.mastery > MASTERED, "{v:?}");

    // At the due date the graph applies the same 0.7 as SrsCard::strength.
    let due = at(&card.due_at);
    let before = g.concept_view(v.id, at(&card.last_reviewed_at)).unwrap().unwrap();
    let at_due = g.concept_view(v.id, due).unwrap().unwrap();
    assert!((at_due.mastery / before.mastery - DUE_RETENTION).abs() < 1e-6);
    let strength_ratio = card.strength(due) / card.strength(at(&card.last_reviewed_at));
    assert!((strength_ratio - DUE_RETENTION).abs() < 0.02, "{strength_ratio}");

    // Failed card: weak, due now, linked to both tags and the lesson.
    let weak: Vec<String> = g.weakest_concepts(days(3.0), 10).unwrap().into_iter().map(|c| c.name).collect();
    assert!(weak.contains(&"oxidation".to_string()) && weak.contains(&"reduction".to_string()), "{weak:?}");
    let due_now: Vec<String> = g.review_due(days(3.0), 10).unwrap().into_iter().map(|c| c.name).collect();
    assert!(due_now.contains(&"oxidation".to_string()));
    assert!(!due_now.contains(&"Oxidation numbers".to_string()));
    assert!(card.is_due(days(30.0)));
    assert!(g.review_due(days(30.0), 10).unwrap().iter().any(|c| c.name == "Oxidation numbers"));

    // Re-sync after more study updates in place.
    let mut progress2 = progress.clone();
    let c = progress2.cards["e1"].review(1.0, days(4.0));
    progress2.cards.insert("e1".into(), c);
    g.ingest_progress(&progress2, &[chemistry(), corrosion()], days(4.0)).unwrap();
    assert_eq!(g.evidence(None).unwrap().len(), 2);
    assert_eq!(g.concept_view(id(&g, "oxidation"), days(4.0)).unwrap().unwrap().evidence_count, 1);

    // Unknown courses are skipped, not fatal.
    let orphan = progress_with(&[("crs_gone", "x", "y", &[1.0])]);
    assert_eq!(g.ingest_progress(&orphan, &[chemistry()], days(4.0)).unwrap().skipped, 1);
}

#[test]
fn deleted_evidence_stays_deleted_across_resync() {
    let mut g = graph_with_courses();
    let progress = progress_with(&[("crs_chem", "l1", "e1", &[0.0])]);
    let courses = [chemistry()];
    g.ingest_progress(&progress, &courses, days(1.0)).unwrap();
    let ev = g.evidence(Some(id(&g, "oxidation"))).unwrap();
    assert_eq!(ev.len(), 1);
    g.delete_evidence(ev[0].id).unwrap();
    assert_eq!(g.concept_view(id(&g, "oxidation"), days(1.0)).unwrap().unwrap().evidence_count, 0);
    g.ingest_progress(&progress, &courses, days(2.0)).unwrap();
    assert!(g.evidence(None).unwrap().is_empty());
}

#[test]
fn conversation_evidence_moves_mastery() {
    let mut g = graph_with_courses();
    g.record_gap(&["salt bridge"], "asked what a salt bridge does", "chat:1", t0()).unwrap();
    let gap = g.concept_view(id(&g, "salt bridge"), t0()).unwrap().unwrap();
    assert!(gap.mastery < 0.3);

    for i in 0..4 {
        g.record_statement(&["salt-bridges"], 1.0, "explained the salt bridge", "chat:2", days(1.0 + i as f64)).unwrap();
    }
    let after = g.concept_view(gap.id, days(4.0)).unwrap().unwrap();
    assert!(after.mastery > gap.mastery + 0.3, "{after:?}");
    assert!(after.uncertainty < gap.uncertainty);
    assert_eq!(after.evidence_count, 5);

    // Unknown concepts named in chat are created.
    let id_ = g.record_self_report(&["Nernst equation"], 0.8, "", "chat:3", t0()).unwrap();
    assert!(id_ > 0);
    assert!(g.find_concept("nernst equations").unwrap().is_some());

    // Edits rebuild mastery from the log.
    let ev = g.evidence(Some(gap.id)).unwrap();
    let gap_ev = ev.iter().find(|e| e.kind == camp_graph::EvidenceKind::Gap).unwrap();
    g.edit_evidence(gap_ev.id, Some(1.0), None, Some("misheard")).unwrap();
    assert!(g.concept_view(gap.id, days(4.0)).unwrap().unwrap().mastery > after.mastery);

    assert!(matches!(g.record_statement(&["x"], 1.5, "", "chat", t0()), Err(GraphError::Invalid(_))));
    assert!(matches!(g.record_statement(&[], 1.0, "", "chat", t0()), Err(GraphError::Invalid(_))));
}

#[test]
fn decay_lowers_mastery_and_schedules_review() {
    let mut g = Graph::open_in_memory().unwrap();
    g.record_statement(&["entropy"], 1.0, "", "chat", t0()).unwrap();
    let id = id(&g, "entropy");
    let fresh = g.concept_view(id, t0()).unwrap().unwrap();
    let later = g.concept_view(id, days(1.0)).unwrap().unwrap();
    let much_later = g.concept_view(id, days(60.0)).unwrap().unwrap();
    assert!(fresh.mastery > later.mastery && later.mastery > much_later.mastery);
    assert!(later.uncertainty > fresh.uncertainty);
    assert!(g.review_due(t0(), 5).unwrap().is_empty());
    assert_eq!(g.review_due(days(60.0), 5).unwrap()[0].id, id);
}

#[test]
fn readiness_follows_prerequisites() {
    let mut g = graph_with_courses();
    let ready = |g: &Graph, now| g.ready_to_learn(now, 100).unwrap().into_iter().map(|c| c.name).collect::<Vec<_>>();

    let r = ready(&g, t0());
    assert!(r.contains(&"Electron transfer".to_string()), "{r:?}");
    assert!(r.contains(&"oxidation".to_string()));
    assert!(!r.contains(&"Oxidation numbers".to_string()));
    // Inherits the lesson's prerequisites.
    assert!(!r.contains(&"Assigning oxidation states".to_string()));
    // Units and courses are containers, not things to learn.
    assert!(!r.contains(&"Redox basics".to_string()) && !r.contains(&"Electrochemistry".to_string()));

    // Master lesson 1 and "oxidation": lesson 2 opens up, lesson 3 still waits on lesson 2.
    for d in 0..4 {
        g.record_statement(&["Electron transfer", "oxidation"], 1.0, "", "chat", days(d as f64)).unwrap();
    }
    let now = days(3.0);
    let r = ready(&g, now);
    assert!(r.contains(&"Oxidation numbers".to_string()), "{r:?}");
    assert!(r.contains(&"Assigning oxidation states".to_string()));
    assert!(!r.contains(&"Galvanic cells".to_string()));
    assert!(!r.contains(&"Electron transfer".to_string()), "mastered things are not 'ready'");
    // Things with satisfied prerequisites rank first.
    assert_ne!(r[0], "Iron oxide");
}

#[test]
fn neighbourhood() {
    let g = graph_with_courses();
    let n = g.concept_neighbourhood(id(&g, "Oxidation numbers"), 1, t0()).unwrap();
    let names: Vec<_> = n.nodes.iter().map(|c| c.name.as_str()).collect();
    for expected in ["Oxidation numbers", "oxidation", "Galvanic cells", "Redox basics", "Electron transfer"] {
        assert!(names.contains(&expected), "{names:?}");
    }
    assert!(!names.contains(&"Electrochemistry"));
    assert!(n.edges.iter().all(|e| n.nodes.iter().any(|c| c.id == e.src) && n.nodes.iter().any(|c| c.id == e.dst)));
    assert!(g.concept_neighbourhood(id(&g, "Oxidation numbers"), 2, t0()).unwrap().nodes.len() > n.nodes.len());
}

#[test]
fn summary_respects_budget() {
    assert_eq!(Graph::open_in_memory().unwrap().learner_summary(500, t0()).unwrap(), "");
    let mut g = graph_with_courses();
    g.set_profile_fact(FactKind::Goal, "Pass the electrochemistry final in June", 0.9, "chat", t0()).unwrap();
    g.set_profile_fact(FactKind::Preference, "prefers visual explanations", 0.8, "chat", t0()).unwrap();
    g.set_profile_fact(FactKind::Interest, "electric cars", 0.4, "chat", t0()).unwrap();
    g.set_profile_fact(FactKind::Background, "first-year chemistry undergraduate", 0.9, "chat", t0()).unwrap();
    g.record_misconception("thinks electrons flow through the electrolyte", &["salt bridge"], 0.8, "chat", t0()).unwrap();
    let progress = progress_with(&[
        ("crs_chem", "l1", "e1", &[0.2, 0.0]),
        ("crs_chem", "l1", "e2", &[1.0, 1.0]),
        ("crs_chem", "l2", "e3", &[1.0, 1.0, 1.0]),
    ]);
    g.ingest_progress(&progress, &[chemistry()], days(2.0)).unwrap();
    for i in 0..30 {
        g.record_statement(&[&format!("topic number {i}")], (i % 10) as f64 / 10.0, "", "chat", days(1.0)).unwrap();
    }

    let mut last_len = 0;
    for budget in [0, 5, 12, 25, 40, 60, 100, 200, 400, 2000] {
        let s = g.learner_summary(budget, days(3.0)).unwrap();
        assert!(estimate_tokens(&s) <= budget, "budget {budget}: {} tokens\n{s}", estimate_tokens(&s));
        assert!(s.len() >= last_len, "a bigger budget never says less");
        last_len = s.len();
    }
    let small = g.learner_summary(40, days(3.0)).unwrap();
    assert!(small.starts_with("Goals: Pass the electrochemistry final in June\n"), "{small}");
    let full = g.learner_summary(2000, days(3.0)).unwrap();
    for section in ["Goals:", "Prefers:", "Background:", "Interests: electric cars?", "Misconceptions: thinks electrons", "Weak:", "Review:", "Next:", "Strong:"] {
        assert!(full.contains(section), "missing {section}\n{full}");
    }
    assert!(full.contains("[salt bridge]"));
    // Still compact with everything in it.
    assert!(estimate_tokens(&full) < 400, "{}\n{full}", estimate_tokens(&full));
}

#[test]
fn profile_facts_are_the_learners() {
    let mut g = Graph::open_in_memory().unwrap();
    let a = g.set_profile_fact(FactKind::Preference, "Prefers visual explanations", 0.6, "chat:1", t0()).unwrap();
    let b = g.set_profile_fact(FactKind::Preference, "prefers visual explanations.", 0.6, "chat:2", t0()).unwrap();
    assert_eq!(a, b);
    let f = &g.profile_facts().unwrap()[0];
    assert!((f.confidence - 0.84).abs() < 1e-9);
    assert_eq!(f.source, "chat:2");

    g.edit_profile_fact(a, Some("Prefers diagrams over prose"), Some(1.0), days(1.0)).unwrap();
    // The tutor's later guesses don't overwrite the learner's words.
    let c = g.set_profile_fact(FactKind::Preference, "Prefers diagrams over prose", 0.2, "chat:3", days(2.0)).unwrap();
    assert_eq!(c, a);
    let f = &g.profile_facts().unwrap()[0];
    assert_eq!((f.text.as_str(), f.confidence, f.user_edited), ("Prefers diagrams over prose", 1.0, true));

    g.delete_profile_fact(a).unwrap();
    assert!(g.profile_facts().unwrap().is_empty());
    assert!(matches!(g.delete_profile_fact(a), Err(GraphError::NotFound(_))));
}

#[test]
fn misconceptions_lifecycle() {
    let mut g = graph_with_courses();
    let concept = id(&g, "salt bridge");
    let m = g.record_misconception("Electrons flow through the salt bridge", &["salt bridge"], 0.6, "chat:1", t0()).unwrap();
    let low = g.concept_view(concept, t0()).unwrap().unwrap();
    assert_eq!(low.evidence_count, 1);
    g.resolve_misconception(m, days(1.0)).unwrap();
    assert!(g.misconceptions().unwrap()[0].resolved);
    let again = g.record_misconception("electrons flow through the salt bridge!", &["salt-bridge"], 0.6, "chat:2", days(2.0)).unwrap();
    assert_eq!(again, m);
    let mc = &g.misconceptions().unwrap()[0];
    assert_eq!((mc.evidence_count, mc.resolved, mc.concepts.clone()), (2, false, vec![concept]));

    g.edit_misconception(m, "Thinks electrons cross the salt bridge").unwrap();
    assert!(g.misconceptions().unwrap()[0].user_edited);

    g.delete_misconception(m).unwrap();
    assert!(g.misconceptions().unwrap().is_empty());
    assert_eq!(g.concept_view(concept, t0()).unwrap().unwrap().evidence_count, 0);
}

#[test]
fn forget_course_and_all() {
    let mut g = graph_with_courses();
    let progress = progress_with(&[("crs_chem", "l1", "e2", &[1.0]), ("crs_rust", "m1", "f1", &[1.0])]);
    g.ingest_progress(&progress, &[chemistry(), corrosion()], days(1.0)).unwrap();
    g.record_statement(&["Galvanic cells"], 1.0, "", "chat", days(1.0)).unwrap();
    let agent = id(&g, "oxidizing agent");
    assert_eq!(g.concept_view(agent, days(1.0)).unwrap().unwrap().evidence_count, 2);

    g.forget_course("crs_chem").unwrap();
    // Shared with the other course: kept, with only that course's evidence.
    let v = g.concept_view(agent, days(1.0)).unwrap().unwrap();
    assert_eq!(v.evidence_count, 1);
    assert!(g.concept(agent).unwrap().unwrap().sources.iter().all(|s| s.course_id == "crs_rust"));
    // Chemistry-only: gone.
    assert!(g.find_concept("oxidation").unwrap().is_none());
    assert!(g.find_concept("Electrochemistry").unwrap().is_none());
    // Talked about in chat: kept, because the chat evidence isn't the course's.
    assert!(g.find_concept("Galvanic cells").unwrap().is_some());
    assert!(g.edges().unwrap().iter().all(|e| e.course_id.as_deref() != Some("crs_chem")));
    assert!(g.evidence(None).unwrap().iter().all(|e| e.course_id.as_deref() != Some("crs_chem")));

    g.set_profile_fact(FactKind::Goal, "learn chemistry", 1.0, "chat", t0()).unwrap();
    g.forget_all().unwrap();
    let e = g.export(t0()).unwrap();
    assert!(e.concepts.is_empty() && e.edges.is_empty() && e.evidence.is_empty() && e.profile.is_empty() && e.misconceptions.is_empty());
}

#[test]
fn migrations_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join(camp_graph::FILE_NAME);
    {
        let mut g = Graph::open(&path).unwrap();
        assert_eq!(g.schema_version().unwrap(), migrate::LATEST);
        g.set_profile_fact(FactKind::Goal, "keep me", 1.0, "user", t0()).unwrap();
    }
    for _ in 0..2 {
        let g = Graph::open(&path).unwrap();
        assert_eq!(g.schema_version().unwrap(), migrate::LATEST);
        assert_eq!(g.profile_facts().unwrap().len(), 1);
    }
    {
        let conn = rusqlite_conn(&path);
        conn.execute_batch(&format!("PRAGMA user_version = {}", migrate::LATEST + 1)).unwrap();
    }
    assert!(matches!(Graph::open(&path), Err(GraphError::TooNew { .. })));
}

fn rusqlite_conn(path: &std::path::Path) -> rusqlite::Connection {
    rusqlite::Connection::open(path).unwrap()
}

#[test]
fn export_round_trips() {
    let mut g = graph_with_courses();
    g.record_misconception("rust is just dirt", &["iron oxide"], 0.5, "chat", t0()).unwrap();
    g.set_profile_fact(FactKind::Interest, "bikes", 0.7, "chat", t0()).unwrap();
    g.set_embedding(id(&g, "iron oxide"), &[0.5, -1.0]).unwrap();
    let json = g.export_json(t0()).unwrap();
    let back: Export = serde_json::from_str(&json).unwrap();
    assert_eq!(back, g.export(t0()).unwrap());
    assert_eq!(back.concepts.len(), g.concepts().unwrap().len());
    assert!(back.concepts.iter().any(|c| c.embedding.as_deref() == Some(&[0.5, -1.0][..])));
    assert_eq!(back.misconceptions.len(), 1);
    assert_eq!(back.evidence.len(), 1);
}

#[test]
fn manual_merge_and_aliases() {
    let mut g = graph_with_courses();
    g.record_statement(&["oxidising agent"], 1.0, "", "chat", t0()).unwrap();
    let (keep, absorb) = (id(&g, "oxidizing agent"), id(&g, "oxidising agent"));
    assert_ne!(keep, absorb);
    g.merge_concepts(keep, absorb, t0()).unwrap();
    assert_eq!(id(&g, "oxidising agents"), keep);
    assert_eq!(g.concept_view(keep, t0()).unwrap().unwrap().evidence_count, 1);
    assert!(g.concept(absorb).unwrap().is_none());

    g.add_alias(keep, "oxidant").unwrap();
    assert_eq!(id(&g, "oxidants"), keep);
    assert!(g.add_alias(id(&g, "reduction"), "oxidant").is_err());

    g.rename_concept(keep, "Oxidiser", t0()).unwrap();
    assert_eq!(g.concept(keep).unwrap().unwrap().name, "Oxidiser");
    assert_eq!(id(&g, "oxidizing agent"), keep);
    // User-edited concepts survive their course being forgotten.
    g.forget_course("crs_chem").unwrap();
    g.forget_course("crs_rust").unwrap();
    assert!(g.concept(keep).unwrap().is_some());

    g.delete_concept(keep).unwrap();
    assert!(g.concept(keep).unwrap().is_none());
    assert!(g.evidence(None).unwrap().is_empty());
}

/// Embeds by a fixed synonym table, standing in for a real model.
struct Synonyms;
impl ConceptMatcher for Synonyms {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let t = text.to_lowercase();
        Some(if t.contains("oxid") || t.contains("electron acceptor") { vec![1.0, 0.0, 0.1] } else { vec![0.0, 1.0, (t.len() % 7) as f32] })
    }
}

#[test]
fn embedding_hook_merges_synonyms() {
    let mut g = Graph::open_in_memory().unwrap();
    g.set_matcher(Some(Box::new(Synonyms)));
    g.record_statement(&["oxidizing agent"], 1.0, "", "chat", t0()).unwrap();
    g.record_statement(&["electron acceptor"], 1.0, "", "chat", t0()).unwrap();
    let a = id(&g, "oxidizing agent");
    assert_eq!(id(&g, "electron acceptor"), a);
    assert_eq!(g.concept_view(a, t0()).unwrap().unwrap().evidence_count, 2);
    assert!(g.concept(a).unwrap().unwrap().has_embedding);
    // Unrelated names don't merge.
    g.record_statement(&["entropy"], 1.0, "", "chat", t0()).unwrap();
    assert_ne!(id(&g, "entropy"), a);
}

/// Sanity check against the real data directory, read through a temp copy.
/// `cargo test -p camp-graph -- --ignored --nocapture real_data`
#[test]
#[ignore]
fn real_data() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let src = std::path::PathBuf::from(home).join(".metaharness");
    if !src.join("courses").is_dir() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for sub in ["courses", "archives"] {
        std::fs::create_dir_all(tmp.path().join(sub)).unwrap();
    }
    for entry in std::fs::read_dir(src.join("courses")).unwrap().flatten() {
        std::fs::copy(entry.path(), tmp.path().join("courses").join(entry.file_name())).unwrap();
    }
    if src.join("progress.json").exists() {
        std::fs::copy(src.join("progress.json"), tmp.path().join("progress.json")).unwrap();
    }
    let store = camp_core::Store::open(tmp.path()).unwrap();
    let courses: Vec<Course> = store.list_courses().iter().filter_map(|c| store.get_course(&c.id)).collect();
    let now = time::now();
    let mut g = Graph::open(tmp.path().join(camp_graph::FILE_NAME)).unwrap();
    for c in &courses {
        println!("{}: {:?}", c.title, g.ingest_course(c, now).unwrap());
    }
    println!("progress: {:?}", g.ingest_progress(&store.progress(now), &courses, now).unwrap());
    println!("{} concepts, {} edges", g.concepts().unwrap().len(), g.edges().unwrap().len());
    for budget in [60, 150, 400] {
        let s = g.learner_summary(budget, now).unwrap();
        println!("--- summary @ {budget} tokens ({} est.)\n{s}", estimate_tokens(&s));
        assert!(estimate_tokens(&s) <= budget);
    }
}
