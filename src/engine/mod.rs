mod compare;
mod inspect;
mod select;
mod trace;

pub use compare::{compare, Change, Delta, FaceChange, LinkChange};
pub use inspect::{inspect, Inspection, PieceState, PieceSummary};
pub use select::{select, Expansion, Selector, Selection};
pub use trace::{trace, Trace, TraceEnd, TraceStep};
pub use crate::topology::{
    DependencyLink, PiecePreflight, PieceVerdict, Preflight, PreflightSurface, PreflightVerdict,
    RejectedFace, RejectReason,
};
