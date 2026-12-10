use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    Code, Exceeded, Issue, LimitKind, Piece, PieceId, Placement, RootVertex, Source, Subject,
    Vertex, VertexKey, VertexValue,
};

#[derive(Clone, Copy, Debug)]
pub enum Fault {
    Missing(VertexKey),
    Cycle(VertexKey, Source),
    Placement(VertexKey),
}

pub type Resolution = Result<RootVertex, Fault>;

#[derive(Default)]
pub struct Resolutions {
    values: BTreeMap<VertexKey, Resolution>,
    pub steps: usize,
}

impl Resolutions {
    pub fn resolve(pieces: &[&Piece], budget: usize) -> Result<Self, Exceeded> {
        let vertices: BTreeMap<_, _> = pieces
            .iter()
            .flat_map(|piece| &piece.vertices)
            .map(|vertex| (vertex.key, vertex))
            .collect();
        let placements: BTreeMap<PieceId, Placement> = pieces
            .iter()
            .map(|piece| (piece.id, piece.placement))
            .collect();
        let mut resolutions = Self::default();
        for key in vertices.keys().copied() {
            if !resolutions.values.contains_key(&key) {
                resolutions.follow(key, &vertices, &placements, budget)?;
            }
        }
        Ok(resolutions)
    }

    fn follow(
        &mut self,
        start: VertexKey,
        vertices: &BTreeMap<VertexKey, &Vertex>,
        placements: &BTreeMap<PieceId, Placement>,
        budget: usize,
    ) -> Result<(), Exceeded> {
        let mut path = Vec::new();
        let mut positions = BTreeMap::new();
        let mut current = start;
        let result = loop {
            if let Some(known) = self.values.get(&current) {
                break *known;
            }
            if let Some(position) = positions.get(&current).copied() {
                let cycle_entries = &path[position..];
                let anchor = *cycle_entries.iter().min().unwrap_or(&current);
                break Err(Fault::Cycle(anchor, vertices[&anchor].source));
            }
            let Some(row) = vertices.get(&current) else {
                break Err(Fault::Missing(current));
            };
            self.steps += 1;
            Exceeded::check(LimitKind::DependencySteps, budget as u64, self.steps as u64)?;
            positions.insert(current, path.len());
            path.push(current);
            match row.value {
                VertexValue::Owned(point) => {
                    // The owning piece's coordinate system places the root point.
                    let placed = placements
                        .get(&current.piece)
                        .and_then(|placement| placement.apply(point));
                    break match placed {
                        Some(real) => Ok(RootVertex {
                            key: current,
                            point: real,
                            source: row.source,
                        }),
                        None => Err(Fault::Placement(current)),
                    };
                }
                VertexValue::Alias(next) => current = next,
            }
        };
        for key in path {
            self.values.insert(key, result);
        }
        Ok(())
    }

    pub fn get(&self, key: VertexKey) -> Resolution {
        self.values.get(&key).copied().unwrap_or(Err(Fault::Missing(key)))
    }

    pub fn problems(&self, pieces: &[&Piece]) -> Vec<Issue> {
        let mut issues = Vec::new();
        let mut reported: BTreeSet<_> = BTreeSet::new();
        for vertex in pieces.iter().flat_map(|piece| &piece.vertices) {
            let issue = match self.get(vertex.key) {
                Ok(_) => continue,
                Err(Fault::Missing(target)) => Issue::new(
                    Code::MissingVertex,
                    Subject::Vertex(vertex.key),
                    vertex.source,
                    format!("alias chain ends at missing vertex {target}"),
                ),
                Err(Fault::Cycle(anchor, source)) => Issue::new(
                    Code::AliasCycle,
                    Subject::Vertex(vertex.key),
                    vertex.source,
                    format!("alias chain reaches a cycle anchored at {anchor}"),
                )
                .related(source),
                Err(Fault::Placement(owner)) => Issue::new(
                    Code::Placement,
                    Subject::Vertex(vertex.key),
                    vertex.source,
                    format!("alias chain ends at {owner} which has no deliverable position"),
                ),
            };
            // One example per root cause in each piece keeps repeated aliases readable.
            let anchor = match self.get(vertex.key) {
                Err(
                    Fault::Missing(anchor)
                    | Fault::Cycle(anchor, _)
                    | Fault::Placement(anchor),
                ) => anchor,
                Ok(_) => unreachable!(),
            };
            if reported.insert((vertex.key.piece, issue.code, anchor)) {
                issues.push(issue);
            }
        }
        issues
    }
}
