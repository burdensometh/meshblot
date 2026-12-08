use std::collections::BTreeSet;
use std::io::{self, Write};

use crate::engine::Inspection;
use crate::model::Code;
use crate::topology::PieceVerdict;

use super::Output;

/// Writes the file-wide prevalidation report: the three-way verdict, one row
/// per piece with its boundary status and counts, one row per independently
/// verifiable surface and one annotated row per rejected face carrying the
/// original face identity and physical record position.
pub fn write_preflight<W: Write>(
    output: &mut Output<W>,
    state: &Inspection,
) -> io::Result<()> {
    let preflight = state.preflight();
    let mut usable_pieces = 0usize;
    let mut partial_pieces = 0usize;
    let mut rejected_pieces = 0usize;
    let mut unreadable_pieces = 0usize;
    for piece in preflight.pieces.values() {
        match piece.verdict {
            PieceVerdict::Usable => usable_pieces += 1,
            PieceVerdict::Partial => partial_pieces += 1,
            PieceVerdict::Rejected => rejected_pieces += 1,
            PieceVerdict::Unreadable => unreadable_pieces += 1,
        }
    }

    output.line(format_args!(
        "preflight\tv1\t{}\tpies={}\tusable={}\tpartial={}\trejected_pieces={}\tunreadable={}\tfaces={}\taccepted={}\trejected={}\tsurfaces={}",
        preflight.verdict.code(),
        preflight.pieces.len(),
        usable_pieces,
        partial_pieces,
        rejected_pieces,
        unreadable_pieces,
        preflight.accepted.len() + preflight.rejected.len(),
        preflight.accepted.len(),
        preflight.rejected.len(),
        preflight.surfaces.len(),
    ))?;

    for summary in &state.pieces {
        let row = preflight.piece(summary.id);
        let verdict = row
            .map(|piece| piece.verdict.code())
            .unwrap_or_else(|| summary.state.code());
        let boundary = row.map_or(true, |piece| piece.boundary_confirmed);
        let declared = row.map_or(summary.faces, |piece| piece.declared_faces);
        let accepted = row.map_or(summary.accepted_faces, |piece| piece.accepted_faces);
        let rejected = row.map_or(0, |piece| piece.rejected_faces);
        let codes: BTreeSet<Code> = state
            .issues
            .iter()
            .filter(|issue| issue.subject.piece() == Some(summary.id))
            .map(|issue| issue.code)
            .collect();
        output.line(format_args!(
            "piece\t{}\t{}\tboundary={}\tfaces={}\taccepted={}\trejected={}\tstate={}\tdir={}\tdata={}\tcodes={}",
            summary.id,
            verdict,
            if boundary { "confirmed" } else { "unconfirmed" },
            declared,
            accepted,
            rejected,
            summary.state.code(),
            summary.directory,
            summary.payload,
            codes_join(&codes),
        ))?;
    }

    for surface in &preflight.surfaces {
        output.line(format_args!(
            "surface\t{}\tfaces={}\tpieces={}\tinterior={}\tseams={}",
            surface.id,
            surface.members.len(),
            Pieces(&surface.pieces.iter().copied()),
            surface.interior_edges - surface.cross_edges,
            surface.cross_edges,
        ))?;
    }

    for rejected in preflight.rejected.values() {
        let codes = rejected.codes.iter().copied().collect::<BTreeSet<Code>>();
        output.line(format_args!(
            "rejected\t{}\t{}\t{}\tcodes={}\t{}",
            rejected.key,
            rejected.source,
            rejected.reason.code(),
            codes_join(&codes),
            rejected.detail,
        ))?;
    }

    output.line(format_args!(
        "work\tissues={}\talias={}\tedges={}",
        state.issues.len(),
        state.work.alias_steps,
        state.work.checked_edges,
    ))?;
    Ok(())
}

fn codes_join(codes: &BTreeSet<Code>) -> String {
    codes
        .iter()
        .map(|code| code.name())
        .collect::<Vec<_>>()
        .join(",")
}

struct Pieces<'a, I>(&'a I);

impl<'a, I> std::fmt::Display for Pieces<'a, I>
where
    I: Iterator<Item = crate::model::PieceId> + Clone,
{
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, piece) in self.0.clone().enumerate() {
            if index > 0 {
                out.write_str(",")?;
            }
            write!(out, "{piece}")?;
        }
        Ok(())
    }
}
