use std::collections::BTreeMap;
use std::io::{self, Write};

use crate::engine::Selection;
use crate::geometry::{Axis, Cut, CutOrigin, CutPoint, Frame, View};
use crate::model::FaceKey;

use super::Output;

pub fn write_obj<W: Write>(output: &mut Output<W>, selection: &Selection<'_>) -> io::Result<()> {
    output.line(format_args!("# MeshBlot OBJ 1"))?;
    output.line(format_args!(
        "# seeds={} faces={} archive={}",
        selection.seeds.len(),
        selection.faces.len(),
        if selection.source.partial() { "partial" } else { "valid" },
    ))?;

    let mut indexes = BTreeMap::new();
    for (index, (key, vertex)) in selection.vertices().into_iter().enumerate() {
        let index = index + 1;
        indexes.insert(key, index);
        output.line(format_args!("# point {} @{}", key, vertex.source))?;
        output.line(format_args!("v {} {} {}", vertex.point.x, vertex.point.y, vertex.point.z))?;
    }

    let mut group = None;
    for face in selection.emitted_faces() {
        let next_group = (face.face.key.piece, face.face.group);
        if group != Some(next_group) {
            output.line(format_args!("g piece{}_surface{}", next_group.0, next_group.1))?;
            group = Some(next_group);
        }
        let [first, second, third] = face.keys().map(|key| indexes[&key]);
        let key = face.face.key;
        output.line(format_args!(
            "# face {} @{} {}",
            key,
            face.face.source,
            if selection.seeds.contains(&key) { "seed" } else { "closure" },
        ))?;
        output.line(format_args!("f {first} {second} {third}"))?;
    }
    for edge in selection.adjacencies() {
        let [first, second] = edge.proof.locations();
        output.line(format_args!(
            "# edge {} {} {} @{} @{}",
            edge.left,
            edge.right,
            if edge.proof.cross_piece() { "seam" } else { "local" },
            first,
            second,
        ))?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct SvgOptions {
    pub size: [u32; 2],
    pub view: View,
    pub draw_seams: bool,
    pub labels: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            size: [720, 540],
            view: View::Along(Axis::Z),
            draw_seams: true,
            labels: false,
        }
    }
}

pub fn write_svg<W: Write>(
    output: &mut Output<W>,
    selection: &Selection<'_>,
    options: SvgOptions,
) -> io::Result<()> {
    let [width, height] = options.size;
    if width < 32 || height < 32 || width > 8192 || height > 8192 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "SVG dimensions must each be 32..8192"));
    }
    let frame = Frame::fit(selection.emitted_faces(), options.view, width, height);
    output.line(format_args!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    ))?;
    output.line(format_args!("<title>MeshBlot verified mesh</title>"))?;
    output.line(format_args!("<rect width=\"{width}\" height=\"{height}\" fill=\"#f9fafb\"/>"))?;
    write_polygons(output, selection, frame, options.labels)?;
    if options.draw_seams {
        write_seam_lines(output, selection, frame)?;
    }
    output.line(format_args!("</svg>"))
}

fn write_polygons<W: Write>(
    output: &mut Output<W>,
    selection: &Selection<'_>,
    frame: Frame,
    labels: bool,
) -> io::Result<()> {
    let palette = ["#a7c7e7", "#a9d3b5", "#e6c9a8", "#cfbfdb", "#efd0d8", "#bacdd4"];
    for face in selection.emitted_faces() {
        let key = face.face.key;
        let [first, second, third] = face.points().map(|point| frame.project(point));
        let is_seed = selection.seeds.contains(&key);
        let fill = if is_seed { palette[face.face.group as usize % palette.len()] } else { "#e3e8ed" };
        output.line(format_args!(
            "<polygon id=\"face-{}-{}\" points=\"{},{} {},{} {},{}\" fill=\"{}\" stroke=\"#263238\"/>",
            key.piece, key.label, first.x, first.y, second.x, second.y, third.x, third.y, fill,
        ))?;
        if labels {
            let x = (first.x + second.x + third.x) / 3;
            let y = (first.y + second.y + third.y) / 3;
            write_label(output, x, y, key)?;
        }
    }
    Ok(())
}

fn write_label<W: Write>(output: &mut Output<W>, x: i64, y: i64, key: FaceKey) -> io::Result<()> {
    output.line(format_args!(
        "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" font-size=\"11\" font-family=\"monospace\">{key}</text>",
    ))
}

fn write_seam_lines<W: Write>(
    output: &mut Output<W>,
    selection: &Selection<'_>,
    frame: Frame,
) -> io::Result<()> {
    for edge in selection.adjacencies().filter(|edge| edge.proof.cross_piece()) {
        let face = selection.source.topology.faces[&edge.left.face];
        let [first, second] = edge.left.side.endpoints(face.points()).map(|point| frame.project(point));
        output.line(format_args!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#a44d16\" stroke-width=\"2\"/>",
            first.x, first.y, second.x, second.y,
        ))?;
    }
    Ok(())
}

pub fn write_section<W: Write>(
    output: &mut Output<W>,
    selection: &Selection<'_>,
    axis: Axis,
    level: i32,
) -> io::Result<()> {
    output.line(format_args!("section\tv1\t{axis}\t{level}"))?;
    output.line(format_args!(
        "faces\t{}\t{}",
        selection.faces.len(),
        if selection.source.partial() { "partial" } else { "valid" },
    ))?;

    for cut in selection.cross_sections(axis, level) {
        let (kind, points) = match &cut.cut {
            Cut::Point(point) => ("point", std::slice::from_ref(point)),
            Cut::Segment(segment) => ("segment", segment.as_slice()),
            Cut::Coplanar(triangle) => ("coplanar", triangle.as_slice()),
        };
        write!(output, "{kind}\t{}\t{}", cut.face, cut.source)?;
        for point in points {
            write_cut_point(output, *point)?;
        }
        output.write_all(b"\n")?;
    }
    Ok(())
}

fn write_cut_point<W: Write>(output: &mut Output<W>, point: CutPoint) -> io::Result<()> {
    let [first, second] = point.coordinates;
    match point.origin {
        CutOrigin::Vertex(vertex) => write!(output, "\t{first},{second}@vertex/{vertex}"),
        CutOrigin::Edge(side) => write!(output, "\t{first},{second}@edge/{}", side.index()),
    }
}
