use std::collections::BTreeMap;

use crate::model::{
    Code, EdgeKey, HalfEdge, Issue, ResolvedFace, Seam, Side, Source, Subject, VertexKey,
};

use super::validate::{Adjacency, Proof};

#[derive(Clone, Copy)]
struct Use {
    half: HalfEdge,
    ends: [VertexKey; 2],
    source: Source,
}

impl Use {
    fn opposite(self, other: Self) -> bool {
        self.ends == [other.ends[1], other.ends[0]]
    }

    fn issue(self, code: Code, detail: impl Into<String>) -> Issue {
        Issue::new(code, Subject::Edge(self.half), self.source, detail)
    }
}

pub(super) struct Evidence {
    by_side: BTreeMap<HalfEdge, Use>,
    by_ends: BTreeMap<EdgeKey, Vec<Use>>,
}

impl Evidence {
    pub(super) fn from_faces<'a>(faces: impl Iterator<Item = &'a ResolvedFace>) -> Self {
        let mut evidence = Self {
            by_side: BTreeMap::new(),
            by_ends: BTreeMap::new(),
        };
        for face in faces {
            for side in Side::ALL {
                let half = face.face.key.side(side);
                let ends = side.endpoints(face.keys());
                let row = Use {
                    half,
                    ends,
                    source: face.face.source,
                };
                evidence.by_side.insert(half, row);
                evidence.by_ends.entry(EdgeKey::new(ends)).or_default().push(row);
            }
        }
        evidence
    }

    pub(super) fn side_count(&self) -> usize {
        self.by_side.len()
    }

    pub(super) fn verify(
        self,
        seams: &BTreeMap<HalfEdge, Seam>,
        issues: &mut Vec<Issue>,
    ) -> Vec<Adjacency> {
        for seam in seams.values() {
            self.verify_claim(*seam, seams, issues);
        }
        let mut edges = Vec::new();
        for (edge, rows) in &self.by_ends {
            match rows.as_slice() {
                [_] => {}
                [left, right] => {
                    if let Some(proof) = Self::check_pair(*left, *right, seams, issues) {
                        edges.push(Adjacency {
                            edge: *edge,
                            left: left.half,
                            right: right.half,
                            proof,
                        });
                    }
                }
                group => {
                    for (index, row) in group.iter().enumerate() {
                        let other = &group[usize::from(index == 0)];
                        issues.push(
                            row.issue(
                                Code::NonManifold,
                                format!("{} faces use the same undirected vertex pair", group.len()),
                            )
                            .related(other.source),
                        );
                    }
                }
            }
        }
        edges.sort_by_key(|edge| (edge.left, edge.right));
        edges
    }

    fn verify_claim(&self, claim: Seam, seams: &BTreeMap<HalfEdge, Seam>, issues: &mut Vec<Issue>) {
        let claimant = Subject::Edge(claim.edge);
        if claim.edge.face.piece == claim.target.face.piece {
            issues.push(Issue::new(
                Code::SeamPair,
                claimant,
                claim.source,
                "explicit seam must refer to a different piece",
            ));
            return;
        }
        let Some(left) = self.by_side.get(&claim.edge) else {
            issues.push(Issue::new(
                Code::MissingFace,
                claimant,
                claim.source,
                "seam source face is unavailable",
            ));
            return;
        };
        let Some(right) = self.by_side.get(&claim.target) else {
            issues.push(Issue::new(
                Code::MissingFace,
                claimant,
                claim.source,
                format!("claimed neighbor {} is unavailable", claim.target),
            ));
            return;
        };
        if !left.opposite(*right) {
            issues.push(
                Issue::new(
                    Code::SeamDirection,
                    claimant,
                    claim.source,
                    format!("{} does not have the reverse ordered endpoint identities", claim.target),
                )
                .related(right.source),
            );
            return;
        }
        if !seams.get(&claim.target).is_some_and(|returning| returning.target == claim.edge) {
            let mut issue = Issue::new(
                Code::MissingSeam,
                claimant,
                claim.source,
                format!("{} does not attest the return edge", claim.target),
            );
            issue.related = Some(seams.get(&claim.target).map_or(right.source, |returning| returning.source));
            issues.push(issue);
        }
    }

    fn check_pair(
        left: Use,
        right: Use,
        seams: &BTreeMap<HalfEdge, Seam>,
        issues: &mut Vec<Issue>,
    ) -> Option<Proof> {
        if !left.opposite(right) {
            issues.push(left.issue(Code::SeamDirection, "shared edge must be oppositely oriented").related(right.source));
            issues.push(right.issue(Code::SeamDirection, "shared edge must be oppositely oriented").related(left.source));
            return None;
        }
        if left.half.face.piece == right.half.face.piece {
            return Some(Proof::Local {
                left_face: left.source,
                right_face: right.source,
            });
        }
        let forward = seams.get(&left.half).filter(|seam| seam.target == right.half);
        let backward = seams.get(&right.half).filter(|seam| seam.target == left.half);
        match (forward, backward) {
            (Some(first), Some(second)) => Some(Proof::Seam {
                left_row: first.source,
                right_row: second.source,
            }),
            _ => {
                issues.push(
                    left.issue(Code::SeamPair, format!("cross-piece edge to {} lacks two witnesses", right.half))
                        .related(right.source),
                );
                issues.push(
                    right.issue(Code::SeamPair, format!("cross-piece edge to {} lacks two witnesses", left.half))
                        .related(left.source),
                );
                None
            }
        }
    }
}
