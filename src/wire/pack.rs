use std::collections::BTreeSet;

use crate::model::{Code, Exceeded, Issue, LimitKind, Limits, Piece, Source, Subject, VertexValue};

use super::bytes::Bytes;
use super::layout::{Counts, Header, ENTRY, HEADER};
use super::payload::encode_piece;
use super::{crc32, Entry, ReadError};

pub fn encode(pieces: &[Piece], limits: Limits) -> Result<Vec<u8>, ReadError> {
    Exceeded::check(LimitKind::Pieces, limits.pieces as u64, pieces.len() as u64)?;
    Exceeded::check(LimitKind::Pieces, u32::MAX as u64, pieces.len() as u64)?;
    let directory_length = ENTRY
        .checked_mul(pieces.len())
        .ok_or_else(|| size_error("directory length overflow"))?;
    let data_start = HEADER
        .checked_add(directory_length)
        .ok_or_else(|| size_error("archive data offset overflow"))?;
    Exceeded::check(LimitKind::ArchiveBytes, limits.archive_bytes, data_start as u64)?;

    let mut ordered: Vec<_> = pieces.iter().collect();
    ordered.sort_by_key(|piece| piece.id);
    let mut ids = BTreeSet::new();
    let mut payloads = Vec::with_capacity(pieces.len());
    let mut entries = Bytes::reserved(directory_length);
    let mut total_size = data_start;
    let mut total_rows = 0usize;

    for piece in ordered {
        if piece.id.0 == 0 || !ids.insert(piece.id) {
            return Err(piece_error(piece, "zero or repeated piece identity"));
        }
        let counts = Counts::new(piece.vertices.len(), piece.faces.len(), piece.seams.len());
        let rows = counts.total().ok_or_else(|| piece_error(piece, "row count overflow"))?;
        Exceeded::check(LimitKind::PieceRows, limits.rows_per_piece as u64, rows as u64)?;
        Exceeded::check(LimitKind::PieceRows, u32::MAX as u64, rows as u64)?;
        total_rows = total_rows.saturating_add(rows);
        Exceeded::check(LimitKind::Rows, limits.rows as u64, total_rows as u64)?;
        let length = counts
            .length(!piece.placement.is_identity())
            .ok_or_else(|| piece_error(piece, "piece size overflow"))?;
        Exceeded::check(LimitKind::PieceBytes, limits.piece_bytes, length as u64)?;
        let offset = total_size;
        total_size = offset.checked_add(length).ok_or_else(|| piece_error(piece, "archive size overflow"))?;
        Exceeded::check(LimitKind::ArchiveBytes, limits.archive_bytes, total_size as u64)?;

        let data = canonical_payload(piece, counts, length)?;
        Entry::for_write(
            piece.id,
            Source::new(offset as u64, length as u64),
            crc32(&data),
            rows,
            piece.own_bounds(),
        )
        .write(&mut entries);
        payloads.push(data);
    }

    let mut archive = Bytes::reserved(total_size);
    Header {
        declared_bytes: total_size as u64,
        count: pieces.len(),
        directory_crc: crc32(entries.slice()),
    }
    .write(&mut archive);
    archive.add(entries.slice());
    for payload in payloads {
        archive.add(&payload);
    }
    Ok(archive.finish())
}

fn piece_error(piece: &Piece, detail: &str) -> ReadError {
    ReadError::Format(Issue::new(Code::Record, Subject::Piece(piece.id), piece.source, detail))
}

fn placement_error(piece: &Piece, detail: &str) -> ReadError {
    ReadError::Format(Issue::new(Code::Placement, Subject::Piece(piece.id), piece.source, detail))
}

fn size_error(detail: &str) -> ReadError {
    ReadError::Format(Issue::new(
        Code::Header,
        Subject::Archive,
        Source::new(0, 0),
        detail,
    ))
}

fn canonical_payload(piece: &Piece, counts: Counts, length: usize) -> Result<Vec<u8>, ReadError> {
    let mut vertices = piece.vertices.clone();
    let mut faces = piece.faces.clone();
    let mut seams = piece.seams.clone();
    vertices.sort_by_key(|vertex| vertex.key);
    faces.sort_by_key(|face| face.key);
    seams.sort_by_key(|seam| seam.edge);

    if !piece.placement.valid() {
        return Err(placement_error(piece, "piece coordinate system reuses an axis or has an invalid origin"));
    }
    for vertex in &vertices {
        let invalid = match vertex.value {
            VertexValue::Owned(point) => !point.in_domain(),
            VertexValue::Alias(alias) => !alias.valid(),
        };
        if vertex.key.piece != piece.id || vertex.key.label == 0 || invalid {
            return Err(piece_error(piece, "invalid owner or value for vertex"));
        }
        if let VertexValue::Owned(point) = vertex.value {
            if piece.placement.apply(point).is_none() {
                return Err(placement_error(
                    piece,
                    "owned point maps outside the deliverable coordinate domain",
                ));
            }
        }
    }
    for face in &faces {
        if face.key.piece != piece.id || face.key.label == 0 || face.labels.contains(&0) {
            return Err(piece_error(piece, "invalid face owner or label"));
        }
    }
    for seam in &seams {
        if seam.edge.face.piece != piece.id
            || seam.edge.face.label == 0
            || seam.target.face.piece.0 == 0
            || seam.target.face.label == 0
        {
            return Err(piece_error(piece, "invalid seam owner or target address"));
        }
    }
    if vertices.windows(2).any(|rows| rows[0].key == rows[1].key)
        || faces.windows(2).any(|rows| rows[0].key == rows[1].key)
        || seams.windows(2).any(|rows| rows[0].edge == rows[1].edge)
    {
        return Err(piece_error(piece, "record identity repeated within a piece"));
    }
    Ok(encode_piece(piece, &vertices, &faces, &seams, counts, length))
}
