use std::collections::BTreeMap;

use crate::model::{
    AxisDirection, Code, Face, FaceKey, Issue, Limits, Piece, PieceId, Placement, Point, Seam,
    Side, Source, Subject, Vertex, VertexKey, VertexValue,
};

use super::bytes::{Bytes, Window};
use super::layout::{Counts, FACE, HAS_PLACEMENT, PIECE_HEADER, PIECE_MAGIC, PLACEMENT, SEAM, VERTEX};
use super::Entry;

pub(super) fn decode(bytes: &[u8], entry: &Entry, limits: Limits) -> Result<Piece, Issue> {
    let mut cursor = Window::new(bytes, entry.payload.offset);
    let from_header = |detail| {
        Issue::new(
            Code::PieceHeader,
            Subject::Piece(entry.id),
            Source::new(entry.payload.offset, PIECE_HEADER as u64),
            detail,
        )
    };
    let (counts, has_placement) = decode_header(&mut cursor, entry.id)
        .ok_or_else(|| from_header("invalid piece header or identity mismatch"))?;
    if counts.length(has_placement) != Some(bytes.len()) || counts.total() != Some(entry.rows) {
        return Err(from_header("row counts, physical length and directory disagree"));
    }
    if entry.rows > limits.rows_per_piece {
        return Err(Issue::new(
            Code::Limit,
            Subject::Piece(entry.id),
            entry.directory_source,
            "piece row budget exceeded",
        ));
    }
    let placement = if has_placement {
        let source = Source::new(cursor.at(), PLACEMENT as u64);
        decode_placement(&mut cursor).ok_or_else(|| {
            Issue::new(
                Code::Placement,
                Subject::Piece(entry.id),
                source,
                "invalid origin, axis direction or reused axis in the piece coordinate system",
            )
        })?
    } else {
        Placement::IDENTITY
    };
    let mut piece = Piece {
        id: entry.id,
        source: entry.payload,
        placement,
        vertices: Vec::with_capacity(counts.vertices),
        faces: Vec::with_capacity(counts.faces),
        seams: Vec::with_capacity(counts.seams),
    };
    read_vertices(&mut cursor, counts.vertices, &mut piece)?;
    read_faces(&mut cursor, counts.faces, &mut piece)?;
    read_seams(&mut cursor, counts.seams, &mut piece)?;
    debug_assert_eq!(cursor.left(), 0);
    for vertex in &piece.vertices {
        if let VertexValue::Owned(point) = vertex.value {
            if placement.apply(point).is_none() {
                return Err(Issue::new(
                    Code::Placement,
                    Subject::Vertex(vertex.key),
                    vertex.source,
                    "owned point maps outside the deliverable coordinate domain",
                ));
            }
        }
    }
    if piece.own_bounds() != entry.owned_bounds {
        return Err(Issue::new(
            Code::BadBounds,
            Subject::Piece(entry.id),
            entry.directory_source,
            "owned point bounds disagree with the exact payload",
        )
        .related(entry.payload));
    }
    Ok(piece)
}

fn decode_header(cursor: &mut Window<'_>, id: PieceId) -> Option<(Counts, bool)> {
    if cursor.take(4)? != PIECE_MAGIC || cursor.u32()? != id.0 {
        return None;
    }
    let counts = Counts::decode(cursor)?;
    let flags = cursor.u32()?;
    if flags & !HAS_PLACEMENT != 0 {
        return None;
    }
    cursor.zero(8)?;
    Some((counts, flags & HAS_PLACEMENT != 0))
}

fn decode_placement(cursor: &mut Window<'_>) -> Option<Placement> {
    let origin = Point::new(cursor.i32()?, cursor.i32()?, cursor.i32()?);
    let axes = [
        AxisDirection::from_index(cursor.u8()?)?,
        AxisDirection::from_index(cursor.u8()?)?,
        AxisDirection::from_index(cursor.u8()?)?,
    ];
    cursor.zero(1)?;
    Placement::new(origin, axes)
}

fn invalid_row(piece: PieceId, source: Source, detail: &str) -> Issue {
    Issue::new(Code::Record, Subject::Piece(piece), source, detail)
}

fn read_vertices(cursor: &mut Window<'_>, count: usize, piece: &mut Piece) -> Result<(), Issue> {
    let mut seen = BTreeMap::new();
    for _ in 0..count {
        let (source, mut row) = cursor.row(VERTEX).ok_or_else(|| {
            invalid_row(piece.id, Source::new(cursor.at(), 0), "short vertex row")
        })?;
        let (key, value) = vertex_fields(&mut row, piece.id)
            .ok_or_else(|| invalid_row(piece.id, source, "invalid vertex fields or coordinate"))?;
        if let Some(previous) = seen.insert(key, source) {
            return Err(Issue::new(Code::DuplicateVertex, Subject::Vertex(key), source, "repeated vertex")
                .related(previous));
        }
        piece.vertices.push(Vertex { key, value, source });
    }
    Ok(())
}

fn vertex_fields(row: &mut Window<'_>, piece: PieceId) -> Option<(VertexKey, VertexValue)> {
    let key = VertexKey::new(piece, row.u32()?);
    if !key.valid() {
        return None;
    }
    let tag = row.u32()?;
    let value = match tag {
        0 => {
            let point = Point::new(row.i32()?, row.i32()?, row.i32()?);
            if !point.in_domain() {
                return None;
            }
            VertexValue::Owned(point)
        }
        1 => {
            let alias = VertexKey::new(PieceId(row.u32()?), row.u32()?);
            row.zero(4)?;
            if !alias.valid() {
                return None;
            }
            VertexValue::Alias(alias)
        }
        _ => return None,
    };
    row.zero(4)?;
    Some((key, value))
}

fn read_faces(cursor: &mut Window<'_>, count: usize, piece: &mut Piece) -> Result<(), Issue> {
    let mut seen = BTreeMap::new();
    for _ in 0..count {
        let (source, mut row) = cursor.row(FACE).ok_or_else(|| {
            invalid_row(piece.id, Source::new(cursor.at(), 0), "short face row")
        })?;
        let face = face_fields(&mut row, piece.id, source)
            .ok_or_else(|| invalid_row(piece.id, source, "invalid face fields"))?;
        if let Some(previous) = seen.insert(face.key, source) {
            return Err(Issue::new(Code::DuplicateFace, Subject::Face(face.key), source, "repeated face")
                .related(previous));
        }
        piece.faces.push(face);
    }
    Ok(())
}

fn face_fields(row: &mut Window<'_>, piece: PieceId, source: Source) -> Option<Face> {
    let label = row.u32()?;
    let labels = [row.u32()?, row.u32()?, row.u32()?];
    let group = row.u32()?;
    row.zero(4)?;
    if label == 0 || labels.contains(&0) {
        return None;
    }
    Some(Face {
        key: FaceKey::new(piece, label),
        labels,
        group,
        source,
    })
}

fn read_seams(cursor: &mut Window<'_>, count: usize, piece: &mut Piece) -> Result<(), Issue> {
    let mut seen = BTreeMap::new();
    for _ in 0..count {
        let (source, mut row) = cursor.row(SEAM).ok_or_else(|| {
            invalid_row(piece.id, Source::new(cursor.at(), 0), "short seam row")
        })?;
        let seam = seam_fields(&mut row, piece.id, source)
            .ok_or_else(|| invalid_row(piece.id, source, "invalid seam fields"))?;
        if let Some(previous) = seen.insert(seam.edge, source) {
            return Err(Issue::new(Code::DuplicateSeam, Subject::Edge(seam.edge), source, "repeated seam")
                .related(previous));
        }
        piece.seams.push(seam);
    }
    Ok(())
}

fn seam_fields(row: &mut Window<'_>, piece: PieceId, source: Source) -> Option<Seam> {
    let owner = row.u32()?;
    let side = Side::from_index(row.u8()?)?;
    let target_side = Side::from_index(row.u8()?)?;
    row.zero(2)?;
    let target_piece = PieceId(row.u32()?);
    let target_label = row.u32()?;
    row.zero(8)?;
    if owner == 0 || target_piece.0 == 0 || target_label == 0 {
        return None;
    }
    Some(Seam {
        edge: FaceKey::new(piece, owner).side(side),
        target: FaceKey::new(target_piece, target_label).side(target_side),
        source,
    })
}

pub(super) fn encode_piece(
    piece: &Piece,
    vertices: &[Vertex],
    faces: &[Face],
    seams: &[Seam],
    counts: Counts,
    capacity: usize,
) -> Vec<u8> {
    let mut bytes = Bytes::reserved(capacity);
    bytes.add(PIECE_MAGIC);
    bytes.u32(piece.id.0);
    counts.write(&mut bytes);
    let placed = !piece.placement.is_identity();
    bytes.u32(if placed { HAS_PLACEMENT } else { 0 });
    bytes.zero(8);
    if placed {
        for coordinate in piece.placement.origin.values() {
            bytes.i32(coordinate);
        }
        for direction in piece.placement.axes {
            bytes.u8(direction.index());
        }
        bytes.u8(0);
    }
    for vertex in vertices {
        bytes.u32(vertex.key.label);
        match vertex.value {
            VertexValue::Owned(point) => {
                bytes.u32(0);
                for coordinate in point.values() {
                    bytes.i32(coordinate);
                }
            }
            VertexValue::Alias(alias) => {
                bytes.u32(1);
                bytes.u32(alias.piece.0);
                bytes.u32(alias.label);
                bytes.zero(4);
            }
        }
        bytes.zero(4);
    }
    for face in faces {
        bytes.u32(face.key.label);
        for label in face.labels {
            bytes.u32(label);
        }
        bytes.u32(face.group);
        bytes.zero(4);
    }
    for seam in seams {
        bytes.u32(seam.edge.face.label);
        bytes.u8(seam.edge.side.index() as u8);
        bytes.u8(seam.target.side.index() as u8);
        bytes.zero(2);
        bytes.u32(seam.target.face.piece.0);
        bytes.u32(seam.target.face.label);
        bytes.zero(8);
    }
    debug_assert_eq!(capacity, bytes.len());
    bytes.finish()
}
