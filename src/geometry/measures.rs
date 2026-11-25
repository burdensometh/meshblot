use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Bounds, PieceId, Point, ResolvedFace, VertexKey};

pub fn triangle_normal([first, second, third]: [Point; 3]) -> [i128; 3] {
    let [ax, ay, az] = second.displacement(first);
    let [bx, by, bz] = third.displacement(first);
    [
        ay * bz - az * by,
        az * bx - ax * bz,
        ax * by - ay * bx,
    ]
}

fn orientation_volume(points: [Point; 3]) -> i128 {
    let first = points[0].values().map(i128::from);
    let second = points[1].values().map(i128::from);
    let third = points[2].values().map(i128::from);
    first[0] * (second[1] * third[2] - second[2] * third[1])
        + first[1] * (second[2] * third[0] - second[0] * third[2])
        + first[2] * (second[0] * third[1] - second[1] * third[0])
}

#[derive(Clone, Debug, Default)]
pub struct SurfaceGroup {
    pub faces: usize,
    pub area: f64,
    pub bounds: Option<Bounds>,
    pub oriented_volume6: i128,
    pub vector_area2: [i128; 3],
}

impl SurfaceGroup {
    fn append(&mut self, face: ResolvedFace) {
        let points = face.points();
        let normal = triangle_normal(points);
        self.faces += 1;
        self.bounds = Some(self.bounds.map_or(face.bounds(), |bounds| bounds.union(face.bounds())));
        let [x, y, z] = normal.map(|value| value as f64);
        self.area += x.hypot(y).hypot(z) * 0.5;
        self.oriented_volume6 += orientation_volume(points);
        for (sum, value) in self.vector_area2.iter_mut().zip(normal) {
            *sum += value;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MeshMeasures {
    pub vertices: usize,
    pub distinct_positions: usize,
    pub supplying_pieces: BTreeSet<PieceId>,
    pub triangles: SurfaceGroup,
    pub groups: BTreeMap<u32, SurfaceGroup>,
}

impl MeshMeasures {
    pub fn calculate<'a>(faces: impl IntoIterator<Item = &'a ResolvedFace>) -> Self {
        let mut measures = Self::default();
        let mut vertices: BTreeSet<VertexKey> = BTreeSet::new();
        let mut positions: BTreeSet<Point> = BTreeSet::new();
        for face in faces {
            for vertex in face.roots {
                if vertices.insert(vertex.key) {
                    positions.insert(vertex.point);
                    measures.supplying_pieces.insert(vertex.key.piece);
                }
            }
            measures.triangles.append(*face);
            measures.groups.entry(face.face.group).or_default().append(*face);
        }
        measures.vertices = vertices.len();
        measures.distinct_positions = positions.len();
        measures
    }
}
