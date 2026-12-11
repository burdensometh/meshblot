//! Opt-in strict fan partition precheck.
//!
//! The default topology rules only look at individual edges, so two groups of
//! faces may meet at exactly one resolved vertex while every edge stays valid.
//! Such a star has more than one face fan. A downstream that accepts only one
//! fan per vertex cannot consume those faces even though the archive passes the
//! ordinary audit. This module records the fan groups at every offending vertex
//! together with each face that has to stay out of a strict delivery.
//!
//! Faces are grouped by resolved vertex identity, never by coordinates. Two
//! pieces that hold points at exactly the same position but own independent
//! vertex rows are therefore partitioned separately and remain deliverable.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{FaceKey, ResolvedFace, Source, VertexKey};

use super::stars::{survey_stars, StarKind};
use super::Adjacency;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StrictMember {
    pub face: FaceKey,
    pub source: Source,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StrictFan {
    pub root: FaceKey,
    pub size: usize,
    pub terminal_sides: usize,
    pub members: Vec<StrictMember>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StrictVertex {
    pub key: VertexKey,
    pub source: Option<Source>,
    pub kind: StarKind,
    pub fans: Vec<StrictFan>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StrictReport {
    /// Vertices whose star is not a single interior or boundary fan.
    pub vertices: Vec<StrictVertex>,
    /// Faces that cannot enter a strict delivery.
    pub rejected_faces: BTreeSet<FaceKey>,
    /// Number of removal rounds needed to reach a stable face set.
    pub rounds: usize,
}

impl StrictReport {
    pub fn rejected(&self) -> bool {
        !self.vertices.is_empty()
    }

    pub fn is_clean(&self) -> bool {
        !self.rejected()
    }

    pub fn rejected_face_count(&self) -> usize {
        self.rejected_faces.len()
    }
}

/// Partition the face set into single fans at every used vertex.
///
/// Vertices with several fans, or with one irregular fan, reject every face of
/// every group. Rejected faces can split a fan at another vertex, so the pass
/// repeats until no remaining vertex is rejected. Co-located pieces that own
/// distinct vertex identities never collide here.
pub fn strict_partition<'a>(
    faces: impl IntoIterator<Item = &'a ResolvedFace>,
    edges: impl IntoIterator<Item = &'a Adjacency>,
) -> StrictReport {
    let map: BTreeMap<FaceKey, &ResolvedFace> = faces
        .into_iter()
        .map(|face| (face.face.key, face))
        .collect();
    let all_edges: Vec<&Adjacency> = edges.into_iter().collect();
    let mut active: BTreeSet<FaceKey> = map.keys().copied().collect();
    let mut report = StrictReport::default();

    loop {
        if active.is_empty() {
            break;
        }
        let members: Vec<&ResolvedFace> = active
            .iter()
            .filter_map(|key| map.get(key).copied())
            .collect();
        let internal: Vec<&Adjacency> = all_edges
            .iter()
            .copied()
            .filter(|edge| active.contains(&edge.left.face) && active.contains(&edge.right.face))
            .collect();
        let stars = survey_stars(members, internal);
        let mut rejected = BTreeSet::new();
        for star in stars {
            if matches!(star.kind, StarKind::Interior | StarKind::Boundary) {
                continue;
            }
            let source = star
                .fans
                .iter()
                .flat_map(|fan| fan.members.iter())
                .find_map(|face| {
                    map.get(face)
                        .and_then(|row| row.roots.iter().find(|root| root.key == star.key))
                        .map(|root| root.source)
                });
            let fans: Vec<StrictFan> = star
                .fans
                .iter()
                .map(|fan| StrictFan {
                    root: fan.root,
                    size: fan.size,
                    terminal_sides: fan.terminal_sides,
                    members: fan
                        .members
                        .iter()
                        .filter_map(|face| {
                            map.get(face).map(|row| StrictMember {
                                face: *face,
                                source: row.face.source,
                            })
                        })
                        .collect(),
                })
                .collect();
            for fan in &star.fans {
                rejected.extend(fan.members.iter().copied());
            }
            report.vertices.push(StrictVertex {
                key: star.key,
                source,
                kind: star.kind,
                fans,
            });
        }
        if rejected.is_empty() {
            break;
        }
        report.rounds += 1;
        report.rejected_faces.extend(rejected.iter().copied());
        active.retain(|key| !rejected.contains(key));
    }
    report
}
