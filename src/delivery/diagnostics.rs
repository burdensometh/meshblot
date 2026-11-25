use std::io::{self, Write};

use crate::engine::Selection;
use crate::topology::{survey_stars, Route, StarKind};

use super::Output;

pub fn write_stars<W: Write>(
    output: &mut Output<W>,
    selection: &Selection<'_>,
    all: bool,
) -> io::Result<()> {
    let stars = survey_stars(selection.emitted_faces(), selection.adjacencies());
    let mut tally = [0usize; 4];
    for star in &stars {
        let index = match star.kind {
            StarKind::Interior => 0,
            StarKind::Boundary => 1,
            StarKind::Split => 2,
            StarKind::Branched => 3,
        };
        tally[index] += 1;
    }
    let [interior, boundary, split, branched] = tally;
    output.line(format_args!(
        "stars\tv1\tfaces={}\tinterior={interior}\tboundary={boundary}\tsplit={split}\tbranched={branched}\tpartial={}",
        selection.faces.len(), selection.source.partial(),
    ))?;
    for star in &stars {
        if !all && matches!(star.kind, StarKind::Interior | StarKind::Boundary) {
            continue;
        }
        write!(output, "vertex\t{}\t{}\tfaces={}", star.key, star.kind.code(), star.members)?;
        for fan in &star.fans {
            write!(output, "\t{}:{}/{}", fan.root, fan.size, fan.terminal_sides)?;
        }
        output.write_all(b"\n")?;
    }
    Ok(())
}

pub fn write_route<W: Write>(output: &mut Output<W>, route: &Route) -> io::Result<()> {
    match route {
        Route::Found { start, goal, steps, visited } => {
            output.line(format_args!(
                "route\tv1\t{start}\t{goal}\tfound\tsteps={}\tvisited={visited}", steps.len(),
            ))?;
            for (index, crossing) in steps.iter().enumerate() {
                let kind = if crossing.proof.cross_piece() { "seam" } else { "local" };
                let [first, second] = crossing.proof.locations();
                output.line(format_args!(
                    "step\t{index}\t{}\t{}\t{kind}\t{first}\t{second}", crossing.from, crossing.to,
                ))?;
            }
        }
        Route::Disconnected { start, goal, visited } => {
            output.line(format_args!("route\tv1\t{start}\t{goal}\tdisconnected\tvisited={visited}"))?;
        }
        Route::Unknown { start, goal, missing } => {
            output.line(format_args!("route\tv1\t{start}\t{goal}\tunknown\tmissing={missing}"))?;
        }
    }
    Ok(())
}
