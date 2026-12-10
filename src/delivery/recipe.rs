use std::io::{self, Write};

use crate::model::{Piece, VertexValue};

use super::Output;

pub fn write_recipe<'a, W: Write>(
    output: &mut Output<W>,
    pieces: impl IntoIterator<Item = &'a Piece>,
) -> io::Result<()> {
    let mut sorted: Vec<_> = pieces.into_iter().collect();
    sorted.sort_by_key(|piece| piece.id);
    output.line(format_args!("meshblot 1"))?;
    for piece in sorted {
        output.write_all(b"\n")?;
        append_piece(output, piece)?;
    }
    Ok(())
}

fn append_piece<W: Write>(output: &mut Output<W>, piece: &Piece) -> io::Result<()> {
    output.line(format_args!("piece {}", piece.id))?;
    let placement = piece.placement;
    if !placement.is_identity() {
        output.line(format_args!(
            "axes {} {} {} {} {} {}",
            placement.origin.x,
            placement.origin.y,
            placement.origin.z,
            placement.axes[0].token(),
            placement.axes[1].token(),
            placement.axes[2].token(),
        ))?;
    }
    let mut vertices: Vec<_> = piece.vertices.iter().collect();
    vertices.sort_by_key(|vertex| vertex.key.label);
    for vertex in vertices {
        let label = vertex.key.label;
        match vertex.value {
            VertexValue::Owned(point) => {
                output.line(format_args!("vertex {label} {} {} {}", point.x, point.y, point.z))?;
            }
            VertexValue::Alias(target) => {
                output.line(format_args!("alias {label} {} {}", target.piece, target.label))?;
            }
        }
    }
    let mut faces: Vec<_> = piece.faces.iter().collect();
    faces.sort_by_key(|face| face.key.label);
    for face in faces {
        let [first, second, third] = face.labels;
        output.line(format_args!(
            "face {} {first} {second} {third} {}",
            face.key.label, face.group,
        ))?;
    }
    let mut seams: Vec<_> = piece.seams.iter().collect();
    seams.sort_by_key(|seam| seam.edge);
    for seam in seams {
        output.line(format_args!(
            "seam {} {} {} {} {}",
            seam.edge.face.label, seam.edge.side.index(), seam.target.face.piece,
            seam.target.face.label, seam.target.side.index(),
        ))?;
    }
    output.line(format_args!("end"))
}
