//! Public facade for face-level prevalidation.
//!
//! [`Preflight`] is produced by [`meshblot::engine::inspect`] and attached to
//! the inspection; call [`preflight`] (or [`meshblot::engine::Inspection::preflight`])
//! to read the three-way verdict, the annotated rejected faces and the
//! independently verifiable surfaces used by partition delivery.

pub use crate::topology::{
    assess_preflight, DependencyLink, PiecePreflight, PieceVerdict, Preflight,
    PreflightSurface as Surface, PreflightVerdict as Verdict, RejectedFace, RejectReason,
};

use crate::engine::Inspection;

/// Returns the prevalidation result attached to an inspection.
pub fn preflight(state: &Inspection) -> &Preflight {
    state.preflight()
}
