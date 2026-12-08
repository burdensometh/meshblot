use std::fmt;
use std::io::{self, Write};

use crate::engine::{Delta, Inspection, PendingCause, Selection, Trace, TraceEnd};
use crate::geometry::SurfaceGroup;
use crate::model::{Bounds, FaceKey, HalfEdge, Issue, PieceId, Source, VertexValue, Work};
use crate::topology::Proof;

use super::Output;

#[derive(Clone, Copy, Debug)]
pub struct AuditOptions {
    pub pieces: bool,
    pub components: bool,
    pub faces: bool,
    pub links: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            pieces: true,
            components: true,
            faces: false,
            links: true,
        }
    }
}

pub fn write_audit<W: Write>(
    output: &mut Output<W>,
    inspection: &Inspection,
    options: AuditOptions,
) -> io::Result<()> {
    output.line(format_args!(
        "archive\tv1\t{}\tbytes={}\tdata={}\tpieces={}\tfaces={}\tissues={}",
        if inspection.partial() { "partial" } else { "valid" },
        inspection.archive_bytes,
        inspection.data_start,
        inspection.pieces.len(),
        inspection.topology.faces.len(),
        inspection.issues.len(),
    ))?;
    if options.pieces {
        for piece in &inspection.pieces {
            output.line(format_args!(
                "piece\t{}\t{}\tdir={}\tdata={}\trows={}\tdecoded={}/{}/{}\taccepted={}\towned={}\tfaced={}",
                piece.id, piece.state.code(), piece.directory, piece.payload, piece.rows,
                piece.vertices, piece.faces, piece.seams, piece.accepted_faces,
                OptionalBounds(piece.owned_bounds), OptionalBounds(piece.face_bounds),
            ))?;
        }
    }

    if options.components {
        for component in inspection.components.iter() {
            output.line(format_args!(
                "component\t{}\tfaces={}\tboundary={}\tlocal={}\tseams={}\tbounds={}\tpieces={}",
                component.id.0, component.members.len(), component.boundary_edges(),
                component.interior_edges - component.cross_edges, component.cross_edges,
                component.bounds, Pieces(component.pieces.iter().copied()),
            ))?;
        }
    }
    if options.faces {
        for face in inspection.topology.faces.values() {
            let [a, b, c] = face.roots;
            output.line(format_args!(
                "face\t{}\t{}\tgroup={}\t{}@{}\t{}@{}\t{}@{}",
                face.face.key, face.face.source, face.face.group,
                a.key, a.source, b.key, b.source, c.key, c.source,
            ))?;
        }
    }

    if options.links {
        for edge in &inspection.topology.edges {
            output.line(format_args!(
                "edge\t{}\t{}\tends={},{}\t{}",
                edge.left, edge.right, edge.edge.0, edge.edge.1, PrintProof(Some(edge.proof)),
            ))?;
        }
    }
    for issue in &inspection.issues {
        write_issue(output, issue)?;
    }
    write_work(output, inspection.work)
}

fn write_issue<W: Write>(output: &mut Output<W>, issue: &Issue) -> io::Result<()> {
    output.line(format_args!(
        "issue\t{}\t{}\t{}\t{}\t{}",
        issue.code.name(), issue.subject, issue.source, OptionalSource(issue.related), issue.detail,
    ))
}

fn write_work<W: Write>(output: &mut Output<W>, work: Work) -> io::Result<()> {
    output.line(format_args!(
        "work\tbytes={}\treads={}\tpieces={}\trows={}\talias={}\tedges={}\tselected={}\tnodes={}",
        work.bytes_read, work.read_ops, work.decoded_pieces, work.decoded_rows,
        work.alias_steps, work.checked_edges, work.selected_faces, work.spatial_nodes,
    ))
}

pub fn write_stats<W: Write>(output: &mut Output<W>, selection: &Selection<'_>) -> io::Result<()> {
    let measures = selection.measures();
    output.line(format_args!(
        "selection\tv1\t{}\tseeds={}\tfaces={}\tcomponents={}\tvertices={}\tpositions={}\ttested={}",
        if selection.source.partial() { "partial" } else { "valid" },
        selection.seeds.len(), selection.faces.len(), selection.components.len(),
        measures.vertices, measures.distinct_positions, selection.tested_faces,
    ))?;
    output.line(format_args!(
        "supply\tpieces={}\towners={}",
        Pieces(selection.witnesses.iter().copied()),
        Pieces(measures.supplying_pieces.iter().copied()),
    ))?;

    let mut cut_edges = 0;
    let mut internal_edges = 0;
    for edge in &selection.source.topology.edges {
        let left = selection.faces.contains(&edge.left.face);
        let right = selection.faces.contains(&edge.right.face);
        cut_edges += usize::from(left != right);
        internal_edges += usize::from(left && right);
    }
    let open_edges = selection.faces.len() * 3 - internal_edges * 2 - cut_edges;
    output.line(format_args!(
        "boundary\topen={open_edges}\tcuts={cut_edges}\tinternal={internal_edges}",
    ))?;
    write_surface(output, "total", measures.triangles)?;
    for (group, surface) in measures.groups {
        write_surface(output, group, surface)?;
    }
    write_work(output, selection.work)
}

fn write_surface<W: Write>(
    output: &mut Output<W>,
    label: impl fmt::Display,
    value: SurfaceGroup,
) -> io::Result<()> {
    let [x, y, z] = value.vector_area2;
    output.line(format_args!(
        "surface\t{label}\tfaces={}\tbounds={}\tarea={:.6}\tvector2={x},{y},{z}\toriented6={}",
        value.faces, OptionalBounds(value.bounds), value.area, value.oriented_volume6,
    ))
}

pub fn write_delta<W: Write>(output: &mut Output<W>, delta: &Delta) -> io::Result<()> {
    output.line(format_args!(
        "compare\tv1\tbefore={}\tafter={}\tunchanged={}\tfaces={}\tlinks={}\tpartial={}/{}",
        delta.before_faces, delta.after_faces, delta.unchanged, delta.faces.len(), delta.links.len(),
        delta.before_partial, delta.after_partial,
    ))?;
    for change in &delta.faces {
        output.line(format_args!(
            "face\t{}\t{}\tbefore={}\tafter={}\tgroup={}\tidentity={}\tpoints={}",
            change.face, change.kind.code(), OptionalSource(change.before_at),
            OptionalSource(change.after_at), change.group_changed, change.identity_changed,
            change.point_changed,
        ))?;
    }
    for change in &delta.links {
        output.line(format_args!(
            "edge\t{}\t{}\t{}\tbefore={}\tafter={}",
            change.left, change.right, change.kind.code(),
            PrintProof(change.before_proof), PrintProof(change.after_proof),
        ))?;
    }
    if delta.has_pending() {
        output.line(format_args!(
            "pending\tfaces={}\tlinks={}",
            delta.pending_face_count(), delta.pending_links.len(),
        ))?;
    }
    for pending in &delta.pending_faces {
        output.line(format_args!(
            "pending-face\t{}\t{}\tmissing={}\tpiece={}",
            pending.face, pending.candidate.code(), pending.missing_from.name(), pending.piece.code(),
        ))?;
        let subject = PendingSubject::Face(pending.face);
        for cause in &pending.causes {
            write_pending_cause(output, subject, cause)?;
        }
    }
    for pending in &delta.pending_links {
        output.line(format_args!(
            "pending-edge\t{}\t{}\t{}\tmissing={}\tendpoints={}",
            pending.left, pending.right, pending.candidate.code(), pending.missing_from.name(),
            pending.endpoints.len(),
        ))?;
        for endpoint in &pending.endpoints {
            output.line(format_args!(
                "pending-endpoint\t{}\t{}\t{}\tpiece={}",
                pending.left, pending.right, endpoint.face, endpoint.piece.code(),
            ))?;
            let subject = PendingSubject::Edge(pending.left, pending.right);
            for cause in &endpoint.causes {
                write_pending_cause(output, subject, cause)?;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum PendingSubject {
    Face(FaceKey),
    Edge(HalfEdge, HalfEdge),
}

fn write_pending_cause<W: Write>(
    output: &mut Output<W>,
    subject: PendingSubject,
    cause: &PendingCause,
) -> io::Result<()> {
    match subject {
        PendingSubject::Face(face) => output.line(format_args!(
            "pending-cause\tface\t{face}\t{}\trelated={}\t{}",
            cause.source, OptionalSource(cause.related), cause.detail,
        )),
        PendingSubject::Edge(left, right) => output.line(format_args!(
            "pending-cause\tedge\t{left}\t{right}\t{}\trelated={}\t{}",
            cause.source, OptionalSource(cause.related), cause.detail,
        )),
    }
}

pub fn write_trace<W: Write>(output: &mut Output<W>, trace: &Trace) -> io::Result<()> {
    output.line(format_args!("trace\tv1\t{}\tsteps={}", trace.start, trace.steps.len()))?;
    for (index, step) in trace.steps.iter().enumerate() {
        let state = if step.rejected_piece { "rejected" } else { "valid" };
        match step.value {
            VertexValue::Owned(point) => output.line(format_args!(
                "vertex\t{index}\t{}\t{}\t{state}\tpoint={point}", step.key, step.source,
            ))?,
            VertexValue::Alias(target) => output.line(format_args!(
                "vertex\t{index}\t{}\t{}\t{state}\ttarget={target}", step.key, step.source,
            ))?,
        }
    }
    match trace.end {
        TraceEnd::Root { owner, point } => output.line(format_args!("end\troot\t{owner}\t{point}")),
        TraceEnd::RejectedRoot { owner, point } => {
            output.line(format_args!("end\trejected-root\t{owner}\t{point}"))
        }
        TraceEnd::Missing { key } => output.line(format_args!("end\tmissing\t{key}")),
        TraceEnd::Loop { entry, first_visit } => {
            output.line(format_args!("end\tloop\t{entry}\t{first_visit}"))
        }
        TraceEnd::Limit { next } => output.line(format_args!("end\tlimit\t{next}")),
    }
}

struct OptionalSource(Option<Source>);
struct OptionalBounds(Option<Bounds>);
struct PrintProof(Option<Proof>);
struct Pieces<I>(I);

impl fmt::Display for OptionalSource {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(source) => fmt::Display::fmt(&source, out),
            None => out.write_str("-"),
        }
    }
}

impl fmt::Display for OptionalBounds {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(bounds) => fmt::Display::fmt(&bounds, out),
            None => out.write_str("-"),
        }
    }
}

impl fmt::Display for PrintProof {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(proof) => {
                let [first, second] = proof.locations();
                let kind = if proof.cross_piece() { "seam" } else { "local" };
                write!(out, "{kind}:{first},{second}")
            }
            None => out.write_str("-"),
        }
    }
}

impl<I> fmt::Display for Pieces<I>
where
    I: Iterator<Item = PieceId> + Clone,
{
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, piece) in self.0.clone().enumerate() {
            if index > 0 {
                out.write_str(",")?;
            }
            fmt::Display::fmt(&piece, out)?;
        }
        Ok(())
    }
}
