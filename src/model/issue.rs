use std::fmt;

use super::{FaceKey, HalfEdge, PieceId, VertexKey};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Source {
    pub offset: u64,
    pub length: u64,
}

impl Source {
    pub const fn new(offset: u64, length: u64) -> Self {
        Self { offset, length }
    }

    pub fn end(self) -> Option<u64> {
        self.offset.checked_add(self.length)
    }

}

impl fmt::Display for Source {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}+{}", self.offset, self.length)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Code {
    Header,
    Directory,
    DuplicatePiece,
    Overlap,
    PieceSpan,
    Checksum,
    PieceHeader,
    Record,
    DuplicateVertex,
    DuplicateFace,
    DuplicateSeam,
    BadBounds,
    Placement,
    MissingVertex,
    AliasCycle,
    Degenerate,
    MissingFace,
    MissingSeam,
    SeamPair,
    SeamDirection,
    NonManifold,
    Dependency,
    Limit,
    Io,
}

impl Code {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Directory => "directory",
            Self::DuplicatePiece => "duplicate-piece",
            Self::Overlap => "overlap",
            Self::PieceSpan => "piece-span",
            Self::Checksum => "checksum",
            Self::PieceHeader => "piece-header",
            Self::Record => "record",
            Self::DuplicateVertex => "duplicate-vertex",
            Self::DuplicateFace => "duplicate-face",
            Self::DuplicateSeam => "duplicate-seam",
            Self::BadBounds => "bad-bounds",
            Self::Placement => "placement",
            Self::MissingVertex => "missing-vertex",
            Self::AliasCycle => "alias-cycle",
            Self::Degenerate => "degenerate",
            Self::MissingFace => "missing-face",
            Self::MissingSeam => "missing-seam",
            Self::SeamPair => "seam-pair",
            Self::SeamDirection => "seam-direction",
            Self::NonManifold => "non-manifold",
            Self::Dependency => "dependency",
            Self::Limit => "limit",
            Self::Io => "io",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Subject {
    Archive,
    Piece(PieceId),
    Vertex(VertexKey),
    Face(FaceKey),
    Edge(HalfEdge),
}

impl Subject {
    pub const fn piece(self) -> Option<PieceId> {
        match self {
            Self::Archive => None,
            Self::Piece(piece) => Some(piece),
            Self::Vertex(key) => Some(key.piece),
            Self::Face(key) => Some(key.piece),
            Self::Edge(key) => Some(key.face.piece),
        }
    }
}

impl fmt::Display for Subject {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Archive => out.write_str("archive"),
            Self::Piece(piece) => write!(out, "piece/{piece}"),
            Self::Vertex(key) => write!(out, "vertex/{key}"),
            Self::Face(key) => write!(out, "face/{key}"),
            Self::Edge(key) => write!(out, "edge/{key}"),
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Issue {
    pub code: Code,
    pub subject: Subject,
    pub source: Source,
    pub related: Option<Source>,
    pub detail: String,
}

impl Issue {
    pub fn new(
        code: Code,
        subject: Subject,
        source: Source,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code,
            subject,
            source,
            related: None,
            detail: detail.into(),
        }
    }

    pub fn related(mut self, other: Source) -> Self {
        self.related = Some(other);
        self
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{} {} at {}",
            self.code.name(),
            self.subject,
            self.source
        )?;
        if let Some(related) = self.related {
            write!(out, " related={related}")?;
        }
        write!(out, ": {}", self.detail)
    }
}
