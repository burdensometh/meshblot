mod aliases;
mod components;
mod incidence;
mod preflight;
mod routes;
mod stars;
mod validate;

pub use components::{Component, ComponentId, Components};
pub use preflight::{
    assess as assess_preflight, DependencyLink, PiecePreflight, PieceVerdict, Preflight,
    RejectedFace, RejectReason, Surface as PreflightSurface, Verdict as PreflightVerdict,
};
pub use routes::{walk_route, Crossing, Route};
pub use stars::{survey_stars, Fan, StarKind, VertexStar};
pub use validate::{inspect_topology, Adjacency, Proof, Topology};
