use std::io::Cursor;

use meshblot::delivery::{write_obj, Output};
use meshblot::engine::{inspect, select, trace, Expansion, Selector, TraceEnd};
use meshblot::geometry::{section, Axis, Cut, Plane};
use meshblot::model::{
    Bounds, Code, Face, FaceKey, Limits, Piece, PieceId, Point, Seam, Side, Source, Vertex,
    VertexKey, VertexValue,
};
use meshblot::wire::{crc32, encode};

const AT: Source = Source::new(0, 0);

fn key(piece: u32, label: u32) -> VertexKey {
    VertexKey::new(PieceId(piece), label)
}

fn triangle(piece: u32) -> Piece {
    let mut result = Piece::empty(PieceId(piece), AT);
    for (label, point) in [(1, Point::ZERO), (2, Point::new(5, 0, 0)), (3, Point::new(0, 5, 0))] {
        result.vertices.push(Vertex { key: key(piece, label), value: VertexValue::Owned(point), source: AT });
    }
    result.faces.push(Face {
        key: FaceKey::new(result.id, 9), labels: [1, 2, 3], group: 34, source: AT,
    });
    result
}

fn seam_pair() -> Vec<Piece> {
    let mut left = triangle(1);
    let mut right = triangle(2);
    right.vertices[0].value = VertexValue::Alias(key(1, 2));
    right.vertices[1].value = VertexValue::Alias(key(1, 1));
    right.vertices[2].value = VertexValue::Owned(Point::new(0, -7, 2));
    let first = left.faces[0].key.side(Side::First);
    let second = right.faces[0].key.side(Side::First);
    left.seams.push(Seam { edge: first, target: second, source: AT });
    right.seams.push(Seam { edge: second, target: first, source: AT });
    vec![left, right, triangle(3)]
}

#[test]
fn complete_window_uses_a_real_reciprocal_edge_and_distinct_owned_points() {
    let limits = Limits::default();
    let mut pieces = seam_pair();
    let bytes = encode(&pieces, limits).unwrap();
    pieces.reverse();
    assert_eq!(bytes, encode(&pieces, limits).unwrap());
    let state = inspect(Cursor::new(&bytes), limits).unwrap();
    assert!(!state.partial());
    assert_eq!(state.components.len(), 2);
    let stats = state.measures();
    assert_eq!((stats.vertices, stats.distinct_positions), (7, 4));

    let selector = Selector {
        region: Some(Bounds::at(Point::new(0, 4, 0))),
        pieces: [PieceId(1)].into_iter().collect(),
        ..Selector::default()
    };
    let all = select(&state, selector.clone());
    assert_eq!(all.seeds.len(), 1);
    assert_eq!(all.faces.len(), 2);
    assert_eq!(all.vertices().len(), 4);
    assert_eq!(all.adjacencies().count(), 1);

    let seeds = select(&state, Selector { expansion: Expansion::Seeds, ..selector });
    assert_eq!(seeds.faces.len(), 1);
    let mut bytes = Vec::new();
    write_obj(&mut Output::new(&mut bytes, 32_768), &all).unwrap();
    let report = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(report.lines().filter(|line| line.starts_with("f ")).count(), 2);
    assert!(report.contains("# face 2:9"));
}

#[test]
fn cause_of_missing_seam_cannot_turn_into_a_mesh_component() {
    let limits = Limits::default();
    let mut pieces = seam_pair();
    pieces[1].seams.clear();
    let bytes = encode(&pieces, limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    assert!(state.partial());
    assert_eq!(state.topology.faces.keys().map(|face| face.piece.0).collect::<Vec<_>>(), [3]);
    assert!(state.issues.iter().any(|issue| issue.code == Code::MissingSeam));
    assert!(state.issues.iter().all(|issue| issue.source.length > 0));
}

#[test]
fn cyclic_address_never_resolves_and_independent_piece_continues() {
    let limits = Limits::default();
    let mut a = triangle(11);
    a.vertices[0].value = VertexValue::Alias(key(19, 1));
    let mut b = triangle(19);
    b.vertices[0].value = VertexValue::Alias(key(11, 1));
    let bytes = encode(&[a, b, triangle(50)], limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    assert_eq!(state.topology.faces.len(), 1);
    assert!(state.issues.iter().any(|issue| issue.code == Code::AliasCycle));
    let chain = trace(&state, key(19, 1), 20);
    assert_eq!(chain.steps.len(), 2);
    assert_eq!(chain.end, TraceEnd::Loop { entry: key(19, 1), first_visit: 0 });
    assert_eq!(trace(&state, key(19, 1), 0).end, TraceEnd::Limit { next: key(19, 1) });
}

#[test]
fn physically_truncated_tail_leaves_verified_prefix() {
    let limits = Limits::default();
    let mut bytes = encode(&[triangle(1), triangle(2)], limits).unwrap();
    bytes.pop();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    assert!(state.partial());
    assert!(state.contains_face(FaceKey::new(PieceId(1), 9)));
    assert!(!state.contains_face(FaceKey::new(PieceId(2), 9)));
}

#[test]
fn exact_section_does_not_round_fractional_contacts() {
    let limits = Limits::default();
    let bytes = encode(&seam_pair(), limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    let outcomes: Vec<_> = state.topology.faces.values().filter_map(|face| {
        section(*face, Plane { axis: Axis::Z, level: 1 })
    }).collect();
    assert_eq!(outcomes.len(), 1);
    let Cut::Segment(segment) = outcomes[0].cut else { panic!("expected a segment") };
    assert_eq!(segment[0].coordinates[0].parts(), (0, 1));
    assert_eq!(segment[1].coordinates[0].parts(), (5, 2));
    assert_eq!(segment[0].coordinates[1].parts(), (-7, 2));
}

#[test]
fn checksum_matches_the_published_crc32_vector() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}
