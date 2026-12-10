use super::{Bounds, FaceKey, HalfEdge, PieceId, Placement, Point, Source, VertexKey};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VertexValue {
    Owned(Point),
    Alias(VertexKey),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Vertex {
    pub key: VertexKey,
    pub value: VertexValue,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Face {
    pub key: FaceKey,
    pub labels: [u32; 3],
    pub group: u32,
    pub source: Source,
}

impl Face {
    pub fn corners(self) -> [VertexKey; 3] {
        self.labels.map(|label| VertexKey::new(self.key.piece, label))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Seam {
    pub edge: HalfEdge,
    pub target: HalfEdge,
    pub source: Source,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub id: PieceId,
    pub source: Source,
    pub placement: Placement,
    pub vertices: Vec<Vertex>,
    pub faces: Vec<Face>,
    pub seams: Vec<Seam>,
}

impl Piece {
    pub fn empty(id: PieceId, source: Source) -> Self {
        Self {
            id,
            source,
            placement: Placement::IDENTITY,
            vertices: Vec::new(),
            faces: Vec::new(),
            seams: Vec::new(),
        }
    }

    pub fn own_bounds(&self) -> Option<Bounds> {
        Bounds::enclosing(self.vertices.iter().filter_map(|vertex| match vertex.value {
            VertexValue::Owned(point) => Some(point),
            VertexValue::Alias(_) => None,
        }))
    }

    pub fn row_count(&self) -> usize {
        self.vertices.len() + self.faces.len() + self.seams.len()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RootVertex {
    pub key: VertexKey,
    pub point: Point,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedFace {
    pub face: Face,
    pub roots: [RootVertex; 3],
}

impl ResolvedFace {
    pub fn keys(self) -> [VertexKey; 3] {
        self.roots.map(|vertex| vertex.key)
    }

    pub fn points(self) -> [Point; 3] {
        self.roots.map(|vertex| vertex.point)
    }

    pub fn bounds(self) -> Bounds {
        let [first, second, third] = self.points();
        Bounds::at(first).include(second).include(third)
    }
}
