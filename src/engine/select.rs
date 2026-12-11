use std::collections::{BTreeMap, BTreeSet};

use crate::geometry::{section, Axis, FaceCut, MeshMeasures, Plane};
use crate::model::{Bounds, FaceKey, PieceId, ResolvedFace, VertexKey, Work};
use crate::topology::{strict_partition, Adjacency, ComponentId, StrictReport};

use super::Inspection;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Expansion {
    Connected,
    Seeds,
}

#[derive(Clone, Debug)]
pub struct Selector {
    pub region: Option<Bounds>,
    pub pieces: BTreeSet<PieceId>,
    pub groups: BTreeSet<u32>,
    pub expansion: Expansion,
}

impl Default for Selector {
    fn default() -> Self {
        Self {
            region: None,
            pieces: BTreeSet::new(),
            groups: BTreeSet::new(),
            expansion: Expansion::Connected,
        }
    }
}

#[derive(Debug)]
pub struct Selection<'a> {
    pub source: &'a Inspection,
    pub seeds: BTreeSet<FaceKey>,
    pub faces: BTreeSet<FaceKey>,
    pub components: BTreeSet<ComponentId>,
    pub witnesses: BTreeSet<PieceId>,
    pub tested_faces: usize,
    pub work: Work,
}

impl<'a> Selection<'a> {
    pub fn emitted_faces(&self) -> impl Iterator<Item = &ResolvedFace> {
        self.faces.iter().map(|key| &self.source.topology.faces[key])
    }

    pub fn vertices(&self) -> BTreeMap<VertexKey, crate::model::RootVertex> {
        let mut vertices = BTreeMap::new();
        for face in self.emitted_faces() {
            for vertex in face.roots {
                vertices.entry(vertex.key).or_insert(vertex);
            }
        }
        vertices
    }

    pub fn adjacencies(&self) -> impl Iterator<Item = &Adjacency> {
        self.faces
            .iter()
            .filter_map(|face| self.source.outgoing.get(face))
            .flatten()
            .map(|&index| &self.source.topology.edges[index])
            .filter(|edge| self.faces.contains(&edge.right.face))
    }

    pub fn measures(&self) -> MeshMeasures {
        MeshMeasures::calculate(self.emitted_faces())
    }

    /// Run the opt-in strict fan partition precheck over the selected faces.
    ///
    /// The default selection and delivery paths never call this; only callers
    /// that ask for strict output use the report to keep multi-fan faces out.
    pub fn strict_precheck(&self) -> StrictReport {
        strict_partition(self.emitted_faces(), self.adjacencies())
    }

    /// A selection that excludes every face the strict precheck rejects.
    ///
    /// Surviving faces keep their original components, so a strict partition
    /// stages every remaining fan rather than dropping whole pieces. Faces that
    /// share only coordinates, with independently owned vertices, are not
    /// affected and stay deliverable.
    pub fn strict(&self) -> Selection<'a> {
        let report = self.strict_precheck();
        self.strict_with(&report)
    }

    /// Apply an already computed strict report to this selection.
    pub fn strict_with(&self, report: &StrictReport) -> Selection<'a> {
        let faces: BTreeSet<FaceKey> = self
            .faces
            .difference(&report.rejected_faces)
            .copied()
            .collect();
        let seeds: BTreeSet<FaceKey> = self.seeds.intersection(&faces).copied().collect();
        let components = faces
            .iter()
            .filter_map(|face| self.source.components.of(*face))
            .collect();
        self.with_faces(faces, seeds, components)
    }

    pub fn cross_sections(&self, axis: Axis, value: i32) -> impl Iterator<Item = FaceCut> + '_ {
        let plane = Plane { axis, level: value };
        self.emitted_faces().filter_map(move |face| section(*face, plane))
    }

    pub(crate) fn component_selection(&self, id: ComponentId) -> Self {
        let mut faces = BTreeSet::new();
        let mut seeds = BTreeSet::new();
        if let Some(component) = self.source.components.get(id) {
            for face in &component.members {
                if self.faces.contains(face) {
                    faces.insert(*face);
                    if self.seeds.contains(face) {
                        seeds.insert(*face);
                    }
                }
            }
        }
        let witnesses = owners(self.source, &faces);
        let work = Work { selected_faces: faces.len(), ..self.work };
        Self {
            source: self.source,
            seeds,
            faces,
            components: BTreeSet::from([id]),
            witnesses,
            tested_faces: self.tested_faces,
            work,
        }
    }

    pub(crate) fn with_faces(
        &self,
        faces: BTreeSet<FaceKey>,
        seeds: BTreeSet<FaceKey>,
        components: BTreeSet<ComponentId>,
    ) -> Self {
        let witnesses = owners(self.source, &faces);
        let work = Work { selected_faces: faces.len(), ..self.work };
        Self {
            source: self.source,
            seeds,
            faces,
            components,
            witnesses,
            tested_faces: self.tested_faces,
            work,
        }
    }
}

pub fn select(inspection: &Inspection, selector: Selector) -> Selection<'_> {
    let (candidates, spatial_nodes, tested_faces) = match selector.region {
        Some(region) => {
            let results = inspection.spatial.search(region);
            (results.keys, results.visited_nodes, results.tested_faces)
        }
        None => {
            let all: Vec<_> = inspection.topology.faces.keys().copied().collect();
            let count = all.len();
            (all, 0, count)
        }
    };

    let seeds: BTreeSet<_> = candidates
        .into_iter()
        .filter(|face| {
            (selector.pieces.is_empty() || selector.pieces.contains(&face.piece))
                && (selector.groups.is_empty()
                    || selector.groups.contains(&inspection.topology.faces[face].face.group))
        })
        .collect();
    let components = seeds
        .iter()
        .filter_map(|face| inspection.components.of(*face))
        .collect::<BTreeSet<_>>();

    let faces = match selector.expansion {
        Expansion::Connected => {
            let mut connected = BTreeSet::new();
            for &component in &components {
                if let Some(component) = inspection.components.get(component) {
                    connected.extend(component.members.iter().copied());
                }
            }
            connected
        }
        Expansion::Seeds => seeds.clone(),
    };

    let witnesses = owners(inspection, &faces);
    let work = Work {
        selected_faces: faces.len(),
        spatial_nodes,
        ..inspection.work
    };
    Selection {
        source: inspection,
        seeds,
        faces,
        components,
        witnesses,
        tested_faces,
        work,
    }
}

fn owners(inspection: &Inspection, faces: &BTreeSet<FaceKey>) -> BTreeSet<PieceId> {
    let mut witnesses = BTreeSet::new();
    for key in faces {
        witnesses.insert(key.piece);
        for root in inspection.topology.faces[key].roots {
            witnesses.insert(root.key.piece);
        }
    }
    witnesses
}
