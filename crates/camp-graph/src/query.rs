//! Questions the tutor asks of the graph.
//!
//! Graphs are small (hundreds to a few thousand concepts), so each query
//! loads a [`Snapshot`] and works in memory.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use camp_core::time::Instant;

use crate::export::{load_edges, load_nodes, load_states, view};
use crate::mastery::MASTERED;
use crate::{ConceptId, ConceptKind, ConceptView, Edge, EdgeKind, Graph, MasteryState, Neighbourhood, Result, ms};

/// How far `part_of` chains are followed when inheriting prerequisites or
/// aggregating mastery. Course > unit > lesson > tag is three.
const MAX_DEPTH: usize = 4;

pub(crate) struct Snapshot {
    pub nodes: Vec<(ConceptId, String, ConceptKind)>,
    index: HashMap<ConceptId, usize>,
    pub states: HashMap<ConceptId, MasteryState>,
    pub edges: Vec<Edge>,
    children: HashMap<ConceptId, Vec<ConceptId>>,
    parents: HashMap<ConceptId, Vec<ConceptId>>,
    prereqs: HashMap<ConceptId, Vec<ConceptId>>,
    pub now_ms: i64,
}

impl Snapshot {
    pub fn load(graph: &Graph, now: Instant) -> Result<Self> {
        let nodes = load_nodes(&graph.conn)?;
        let edges = load_edges(&graph.conn)?;
        let (mut children, mut parents, mut prereqs) = (HashMap::<_, Vec<_>>::new(), HashMap::<_, Vec<_>>::new(), HashMap::<_, Vec<_>>::new());
        for e in &edges {
            match e.kind {
                EdgeKind::PartOf => {
                    children.entry(e.dst).or_default().push(e.src);
                    parents.entry(e.src).or_default().push(e.dst);
                }
                EdgeKind::PrerequisiteOf => prereqs.entry(e.dst).or_default().push(e.src),
                EdgeKind::RelatedTo => {}
            }
        }
        for list in children.values_mut().chain(parents.values_mut()).chain(prereqs.values_mut()) {
            list.sort_unstable();
            list.dedup();
        }
        Ok(Self {
            index: nodes.iter().enumerate().map(|(i, n)| (n.0, i)).collect(),
            nodes,
            states: load_states(&graph.conn)?,
            edges,
            children,
            parents,
            prereqs,
            now_ms: ms(now),
        })
    }

    pub fn view(&self, id: ConceptId) -> Option<ConceptView> {
        let (_, name, kind) = &self.nodes[*self.index.get(&id)?];
        Some(view(id, name, *kind, self.states.get(&id), self.now_ms))
    }

    fn own(&self, id: ConceptId) -> Option<f64> {
        self.states.get(&id).filter(|s| s.evidence_count > 0).map(|s| s.mastery(self.now_ms))
    }

    /// The concept's own mastery or, with no evidence of its own, the mean of
    /// its parts' (a unit is as mastered as its lessons). `None` = unknown.
    pub fn effective(&self, id: ConceptId) -> Option<f64> {
        self.effective_at(id, 0)
    }

    fn effective_at(&self, id: ConceptId, depth: usize) -> Option<f64> {
        if let Some(m) = self.own(id) {
            return Some(m);
        }
        if depth >= MAX_DEPTH {
            return None;
        }
        let known: Vec<f64> = self.children.get(&id)?.iter().filter_map(|c| self.effective_at(*c, depth + 1)).collect();
        (!known.is_empty()).then(|| known.iter().sum::<f64>() / known.len() as f64)
    }

    /// Direct prerequisites plus those of everything the concept is part of:
    /// a tag in lesson 3 needs what lesson 3 needs.
    pub fn prerequisites(&self, id: ConceptId) -> BTreeSet<ConceptId> {
        let mut out = BTreeSet::new();
        let mut ancestors = HashSet::from([id]);
        let mut frontier = vec![id];
        for _ in 0..MAX_DEPTH {
            let mut next = Vec::new();
            for node in &frontier {
                out.extend(self.prereqs.get(node).into_iter().flatten().copied());
                for p in self.parents.get(node).into_iter().flatten() {
                    if ancestors.insert(*p) {
                        next.push(*p);
                    }
                }
            }
            frontier = next;
        }
        out.retain(|p| !ancestors.contains(p));
        out
    }

    fn is_container(&self, id: ConceptId) -> bool {
        self.children
            .get(&id)
            .is_some_and(|cs| cs.iter().any(|c| self.index.get(c).is_some_and(|i| self.nodes[*i].2 == ConceptKind::Topic)))
    }
}

impl Graph {
    /// One concept's learner state now.
    pub fn concept_view(&self, id: ConceptId, now: Instant) -> Result<Option<ConceptView>> {
        Ok(Snapshot::load(self, now)?.view(id))
    }

    /// Concepts with evidence and mastery below the pass mark, weakest first.
    /// Ties go to the concept with more evidence (surer to be weak).
    pub fn weakest_concepts(&self, now: Instant, limit: usize) -> Result<Vec<ConceptView>> {
        let snap = Snapshot::load(self, now)?;
        let mut out: Vec<ConceptView> =
            snap.states.keys().filter_map(|id| snap.view(*id)).filter(|v| v.evidence_count > 0 && v.mastery < MASTERED).collect();
        out.sort_by(|a, b| a.mastery.total_cmp(&b.mastery).then(b.evidence_count.cmp(&a.evidence_count)).then(a.id.cmp(&b.id)));
        out.truncate(limit);
        Ok(out)
    }

    /// Concepts at or above the pass mark, strongest first.
    pub fn strongest_concepts(&self, now: Instant, limit: usize) -> Result<Vec<ConceptView>> {
        let snap = Snapshot::load(self, now)?;
        let mut out: Vec<ConceptView> = snap.states.keys().filter_map(|id| snap.view(*id)).filter(|v| v.mastery >= MASTERED).collect();
        out.sort_by(|a, b| b.mastery.total_cmp(&a.mastery).then(a.id.cmp(&b.id)));
        out.truncate(limit);
        Ok(out)
    }

    /// Not yet mastered, but every prerequisite is (including those inherited
    /// from the lesson or unit it belongs to). Units and courses are left out:
    /// you learn their parts. Concepts with satisfied prerequisites rank above
    /// those with none, then the closest to mastery first.
    pub fn ready_to_learn(&self, now: Instant, limit: usize) -> Result<Vec<ConceptView>> {
        let snap = Snapshot::load(self, now)?;
        let mut ranked: Vec<(usize, f64, ConceptView)> = Vec::new();
        for (id, _, _) in &snap.nodes {
            let current = snap.effective(*id).unwrap_or(0.0);
            if current >= MASTERED || snap.is_container(*id) {
                continue;
            }
            let prereqs = snap.prerequisites(*id);
            if prereqs.iter().all(|p| snap.effective(*p).is_some_and(|m| m >= MASTERED))
                && let Some(v) = snap.view(*id)
            {
                ranked.push((prereqs.len(), current, v));
            }
        }
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.id.cmp(&b.2.id)));
        Ok(ranked.into_iter().take(limit).map(|r| r.2).collect())
    }

    /// Concepts whose review date has passed, most urgent first: weighted by
    /// how overdue and how shaky, as `camp_core::srs::due_cards` does.
    pub fn review_due(&self, now: Instant, limit: usize) -> Result<Vec<ConceptView>> {
        let snap = Snapshot::load(self, now)?;
        let mut due: Vec<(f64, ConceptView)> = snap
            .states
            .iter()
            .filter_map(|(id, s)| {
                let next = s.next_review_ms()?;
                (next <= snap.now_ms).then(|| ((snap.now_ms - next) as f64 * (1.3 - s.mean()), snap.view(*id)))
            })
            .filter_map(|(w, v)| Some((w, v?)))
            .collect();
        due.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        Ok(due.into_iter().take(limit).map(|d| d.1).collect())
    }

    /// Everything within `depth` edges of `id`, in either direction, with
    /// the edges among them.
    pub fn concept_neighbourhood(&self, id: ConceptId, depth: usize, now: Instant) -> Result<Neighbourhood> {
        let snap = Snapshot::load(self, now)?;
        if snap.view(id).is_none() {
            return Err(crate::GraphError::NotFound(format!("concept {id}")));
        }
        let mut adjacent: HashMap<ConceptId, Vec<ConceptId>> = HashMap::new();
        for e in &snap.edges {
            adjacent.entry(e.src).or_default().push(e.dst);
            adjacent.entry(e.dst).or_default().push(e.src);
        }
        let mut seen = BTreeSet::from([id]);
        let mut queue = VecDeque::from([(id, 0)]);
        while let Some((node, d)) = queue.pop_front() {
            if d == depth {
                continue;
            }
            for n in adjacent.get(&node).into_iter().flatten() {
                if seen.insert(*n) {
                    queue.push_back((*n, d + 1));
                }
            }
        }
        Ok(Neighbourhood {
            center: id,
            nodes: seen.iter().filter_map(|n| snap.view(*n)).collect(),
            edges: snap.edges.iter().filter(|e| seen.contains(&e.src) && seen.contains(&e.dst)).cloned().collect(),
        })
    }
}
