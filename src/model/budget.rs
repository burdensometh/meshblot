use std::fmt;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub archive_bytes: u64,
    pub piece_bytes: u64,
    pub pieces: usize,
    pub rows_per_piece: usize,
    pub rows: usize,
    pub read_bytes: u64,
    pub dependency_steps: usize,
    pub output_bytes: u64,
    pub recipe_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            archive_bytes: 128 * 1024 * 1024,
            piece_bytes: 16 * 1024 * 1024,
            pieces: 8_192,
            rows_per_piece: 160_000,
            rows: 500_000,
            read_bytes: 128 * 1024 * 1024,
            dependency_steps: 2_000_000,
            output_bytes: 128 * 1024 * 1024,
            recipe_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Work {
    pub bytes_read: u64,
    pub read_ops: usize,
    pub decoded_pieces: usize,
    pub decoded_rows: usize,
    pub alias_steps: usize,
    pub checked_edges: usize,
    pub selected_faces: usize,
    pub spatial_nodes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitKind {
    ArchiveBytes,
    PieceBytes,
    Pieces,
    PieceRows,
    Rows,
    ReadBytes,
    DependencySteps,
    OutputBytes,
    RecipeBytes,
}

impl fmt::Display for LimitKind {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::ArchiveBytes => "archive-bytes",
            Self::PieceBytes => "piece-bytes",
            Self::Pieces => "pieces",
            Self::PieceRows => "piece-rows",
            Self::Rows => "rows",
            Self::ReadBytes => "read-bytes",
            Self::DependencySteps => "dependency-steps",
            Self::OutputBytes => "output-bytes",
            Self::RecipeBytes => "recipe-bytes",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Exceeded {
    pub kind: LimitKind,
    pub limit: u64,
    pub observed: u64,
}

impl Exceeded {
    pub fn check(kind: LimitKind, limit: u64, observed: u64) -> Result<(), Self> {
        if observed > limit {
            Err(Self {
                kind,
                limit,
                observed,
            })
        } else {
            Ok(())
        }
    }
}

impl fmt::Display for Exceeded {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: {} exceeds {}", self.kind, self.observed, self.limit)
    }
}

impl std::error::Error for Exceeded {}
