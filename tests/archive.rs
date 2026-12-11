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

fn bow_tie() -> Vec<Piece> {
    // Two triangles meeting at exactly one owned vertex. Each face keeps its own
    // edges, so the ordinary edge audit sees a valid mesh while the star at the
    // shared vertex has two fans.
    let mut piece = Piece::empty(PieceId(40), AT);
    for (label, point) in [
        (1, Point::ZERO),
        (2, Point::new(4, 0, 0)),
        (3, Point::new(0, 4, 0)),
        (4, Point::new(-4, 0, 0)),
        (5, Point::new(0, -4, 0)),
    ] {
        piece.vertices.push(Vertex { key: key(40, label), value: VertexValue::Owned(point), source: AT });
    }
    piece.faces.push(Face { key: FaceKey::new(piece.id, 1), labels: [1, 2, 3], group: 5, source: AT });
    piece.faces.push(Face { key: FaceKey::new(piece.id, 2), labels: [1, 4, 5], group: 5, source: AT });
    vec![piece, triangle(50)]
}

#[test]
fn strict_precheck_rejects_each_fan_group_with_its_faces() {
    let limits = Limits::default();
    let bytes = encode(&bow_tie(), limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    assert!(!state.partial(), "the ordinary edge audit is still clean");

    let selection = select(&state, Selector::default());
    assert_eq!(selection.faces.len(), 3);
    let report = selection.strict_precheck();
    assert!(report.rejected());
    assert_eq!(report.vertices.len(), 1);
    let vertex = &report.vertices[0];
    assert_eq!(vertex.key, key(40, 1));
    assert_eq!(vertex.kind, meshblot::topology::StarKind::Split);
    assert_eq!(vertex.fans.len(), 2);
    let roots: Vec<_> = vertex.fans.iter().map(|fan| fan.root).collect();
    assert_eq!(roots, [FaceKey::new(PieceId(40), 1), FaceKey::new(PieceId(40), 2)]);
    assert!(report.rejected_faces.contains(&FaceKey::new(PieceId(40), 1)));
    assert!(report.rejected_faces.contains(&FaceKey::new(PieceId(40), 2)));
    // The co-located, independently owned triangle is never affected.
    assert!(!report.rejected_faces.contains(&FaceKey::new(PieceId(50), 9)));
}

#[test]
fn strict_selection_drops_split_fan_faces_but_keeps_colocated_pieces() {
    let limits = Limits::default();
    let bytes = encode(&bow_tie(), limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    let selection = select(&state, Selector::default());
    let strict = selection.strict();
    assert_eq!(strict.faces, [FaceKey::new(PieceId(50), 9)].into_iter().collect());
    assert_eq!(strict.witnesses, [PieceId(50)].into_iter().collect());

    let mut out = Vec::new();
    write_obj(&mut Output::new(&mut out, 32_768), &strict).unwrap();
    let obj = std::str::from_utf8(&out).unwrap();
    assert_eq!(obj.lines().filter(|line| line.starts_with("f ")).count(), 1);
    assert!(obj.contains("# face 50:9"));
    assert!(!obj.contains("# face 40:1"));
}

#[test]
fn default_selection_keeps_old_rules_and_exports_split_fan_faces() {
    let limits = Limits::default();
    let bytes = encode(&bow_tie(), limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    let selection = select(&state, Selector::default());
    assert_eq!(selection.faces.len(), 3);
    let mut out = Vec::new();
    write_obj(&mut Output::new(&mut out, 32_768), &selection).unwrap();
    let obj = std::str::from_utf8(&out).unwrap();
    assert_eq!(obj.lines().filter(|line| line.starts_with("f ")).count(), 3);
}

#[test]
fn strict_precheck_is_clean_on_a_joined_pair_and_colocated_triangle() {
    let limits = Limits::default();
    let bytes = encode(&seam_pair(), limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    let selection = select(&state, Selector::default());
    assert!(selection.strict_precheck().is_clean());
    assert_eq!(selection.strict().faces, selection.faces);
}

fn cascade() -> Piece {
    // Round 1: vertex 5 is split between faces {2,3} and {5}, so all three are
    // rejected. That leaves faces 1 and 4 sharing only vertex 2, which is a
    // second split that only exists after the first round.
    let mut piece = Piece::empty(PieceId(60), AT);
    let points = [
        (1, Point::new(0, 0, 0)),
        (2, Point::new(0, 0, 5)),
        (3, Point::new(10, 0, 0)),
        (4, Point::new(10, 5, 0)),
        (5, Point::new(5, 10, 0)),
        (6, Point::new(-5, 10, 0)),
        (7, Point::new(-10, 5, 0)),
        (8, Point::new(20, 0, 0)),
        (9, Point::new(20, 5, 0)),
    ];
    for (label, point) in points {
        piece
            .vertices
            .push(Vertex { key: key(60, label), value: VertexValue::Owned(point), source: AT });
    }
    for (label, labels) in [
        (1, [2, 3, 4]),
        (2, [2, 4, 5]),
        (3, [2, 5, 6]),
        (4, [2, 6, 7]),
        (5, [5, 8, 9]),
    ] {
        piece
            .faces
            .push(Face { key: FaceKey::new(piece.id, label), labels, group: 7, source: AT });
    }
    piece
}

#[test]
fn strict_precheck_repeats_until_the_face_set_is_stable() {
    let limits = Limits::default();
    let bytes = encode(&[cascade()], limits).unwrap();
    let state = inspect(Cursor::new(bytes), limits).unwrap();
    assert!(!state.partial(), "the ordinary edge audit is still clean");
    let selection = select(&state, Selector::default());
    let report = selection.strict_precheck();
    assert_eq!(report.rounds, 2);
    // The first split is found on the full set; the second only after pruning.
    let keys: Vec<_> = report.vertices.iter().map(|vertex| vertex.key).collect();
    assert_eq!(keys, [key(60, 5), key(60, 2)]);
    assert_eq!(report.rejected_face_count(), 5);
    assert!(report.rejected_faces.iter().all(|face| face.piece == PieceId(60)));
    // Every face of every fan group is named in the report.
    let named: std::collections::BTreeSet<_> = report
        .vertices
        .iter()
        .flat_map(|vertex| vertex.fans.iter())
        .flat_map(|fan| fan.members.iter().map(|member| member.face))
        .collect();
    assert!(report.rejected_faces.is_subset(&named));
    assert!(selection.strict().faces.is_empty());
}
