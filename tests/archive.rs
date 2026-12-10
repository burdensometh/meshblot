use std::collections::BTreeSet;
use std::io::Cursor;

use meshblot::delivery::{write_obj, write_recipe, Output};
use meshblot::engine::{inspect, select, trace, Expansion, PieceState, Selector, TraceEnd};
use meshblot::geometry::{section, Axis, Cut, Plane};
use meshblot::model::{
    AxisDirection, Bounds, Code, Face, FaceKey, Limits, Piece, PieceId, Placement, Point, Seam,
    Side, Source, Vertex, VertexKey, VertexValue,
};
use meshblot::topology::inspect_topology;
use meshblot::wire::{crc32, encode, read_archive};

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

fn placed_sheet() -> Vec<Piece> {
    let mut left = Piece::empty(PieceId(10), AT);
    for (label, point) in [(1, Point::ZERO), (2, Point::new(4, 0, 0)), (3, Point::new(0, 4, 0))] {
        left.vertices.push(Vertex { key: key(10, label), value: VertexValue::Owned(point), source: AT });
    }
    left.faces.push(Face {
        key: FaceKey::new(PieceId(10), 1), labels: [1, 2, 3], group: 7, source: AT,
    });
    left.seams.push(Seam {
        edge: FaceKey::new(PieceId(10), 1).side(Side::First),
        target: FaceKey::new(PieceId(20), 2).side(Side::First),
        source: AT,
    });

    // The same seam seen through a shifted, x-reversed coordinate system.
    let mut right = Piece::empty(PieceId(20), AT);
    right.placement = Placement::new(
        Point::new(100, 0, 0),
        [AxisDirection::NegX, AxisDirection::PosY, AxisDirection::PosZ],
    )
    .unwrap();
    right.vertices.push(Vertex { key: key(20, 1), value: VertexValue::Alias(key(10, 2)), source: AT });
    right.vertices.push(Vertex { key: key(20, 2), value: VertexValue::Alias(key(10, 1)), source: AT });
    right.vertices.push(Vertex {
        key: key(20, 3),
        value: VertexValue::Owned(Point::new(96, -4, 2)),
        source: AT,
    });
    right.faces.push(Face {
        key: FaceKey::new(PieceId(20), 2), labels: [1, 2, 3], group: 7, source: AT,
    });
    right.seams.push(Seam {
        edge: FaceKey::new(PieceId(20), 2).side(Side::First),
        target: FaceKey::new(PieceId(10), 1).side(Side::First),
        source: AT,
    });

    // A fully flipped system owns the same real triangle as piece 10.
    let mut copy = Piece::empty(PieceId(30), AT);
    copy.placement = Placement::new(
        Point::new(100, 200, 300),
        [AxisDirection::NegX, AxisDirection::NegY, AxisDirection::NegZ],
    )
    .unwrap();
    for (label, point) in [
        (1, Point::new(100, 200, 300)),
        (2, Point::new(96, 200, 300)),
        (3, Point::new(100, 196, 300)),
    ] {
        copy.vertices.push(Vertex { key: key(30, label), value: VertexValue::Owned(point), source: AT });
    }
    copy.faces.push(Face {
        key: FaceKey::new(PieceId(30), 1), labels: [1, 2, 3], group: 9, source: AT,
    });
    vec![left, right, copy]
}

#[test]
fn placed_pieces_deliver_identical_real_geometry() {
    let limits = Limits::default();
    let pieces = placed_sheet();
    let bytes = encode(&pieces, limits).unwrap();

    // The binary record round-trips into the same coordinate systems.
    let archive = read_archive(Cursor::new(&bytes), limits).unwrap();
    let decoded: Vec<Piece> = archive
        .pieces
        .iter()
        .map(|row| row.decoded.clone().expect("all pieces decode"))
        .collect();
    assert_eq!(decoded[0].placement, Placement::IDENTITY);
    assert_eq!(decoded[1].placement, pieces[1].placement);
    assert_eq!(decoded[2].placement, pieces[2].placement);
    assert_eq!(encode(&decoded, limits).unwrap(), bytes);

    let state = inspect(Cursor::new(&bytes), limits).unwrap();
    assert!(!state.partial());
    assert_eq!(state.components.len(), 2);

    // Faces resolve to real positions under their original vertex identities.
    let joined = state.topology.faces[&FaceKey::new(PieceId(20), 2)];
    assert_eq!(joined.keys(), [key(10, 2), key(10, 1), key(20, 3)]);
    assert_eq!(
        joined.points(),
        [Point::new(4, 0, 0), Point::ZERO, Point::new(4, -4, 2)],
    );
    let mirrored = state.topology.faces[&FaceKey::new(PieceId(30), 1)];
    assert_eq!(mirrored.points(), [Point::ZERO, Point::new(4, 0, 0), Point::new(0, 4, 0)]);
    let stats = state.measures();
    assert_eq!((stats.vertices, stats.distinct_positions), (7, 4));

    // Spatial selection works in real coordinates.
    let picked = select(&state, Selector {
        region: Some(Bounds::at(Point::new(4, -4, 2))),
        pieces: [PieceId(20)].into_iter().collect(),
        ..Selector::default()
    });
    assert_eq!(picked.seeds.len(), 1);
    assert_eq!(picked.faces.len(), 2);

    // Export carries real positions, never stored local ones.
    let mut obj = Vec::new();
    write_obj(&mut Output::new(&mut obj, 32_768), &picked).unwrap();
    let obj = std::str::from_utf8(&obj).unwrap();
    assert!(obj.contains("v 4 -4 2"));
    assert!(!obj.contains("v 96 -4 2"));

    // Tracing an owned vertex reports its delivered position.
    let chain = trace(&state, key(20, 3), 10);
    assert_eq!(chain.end, TraceEnd::Root { owner: key(20, 3), point: Point::new(4, -4, 2) });

    // The recipe names each non-identity coordinate system exactly once.
    let mut recipe = Vec::new();
    write_recipe(&mut Output::new(&mut recipe, 32_768), &decoded).unwrap();
    let recipe = std::str::from_utf8(&recipe).unwrap();
    assert!(recipe.contains("axes 100 0 0 -x +y +z"));
    assert!(recipe.contains("axes 100 200 300 -x -y -z"));
    assert!(!recipe.contains("axes 0 0 0"));
}

fn payload_offset(bytes: &[u8], entry: usize) -> usize {
    let at = 48 + entry * 64 + 8;
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize
}

fn fix_crcs(bytes: &mut [u8], entries: usize) {
    for index in 0..entries {
        let at = 48 + index * 64;
        let offset = payload_offset(bytes, index);
        let length = u64::from_le_bytes(bytes[at + 16..at + 24].try_into().unwrap()) as usize;
        let crc = crc32(&bytes[offset..offset + length]);
        bytes[at + 24..at + 28].copy_from_slice(&crc.to_le_bytes());
    }
    let directory = crc32(&bytes[48..48 + 64 * entries]);
    bytes[36..40].copy_from_slice(&directory.to_le_bytes());
}

fn dependent_sheet() -> Vec<Piece> {
    let mut owner = triangle(1);
    owner.placement = Placement::new(
        Point::new(10, 0, 0),
        [AxisDirection::PosX, AxisDirection::PosY, AxisDirection::PosZ],
    )
    .unwrap();
    let mut dependent = triangle(2);
    dependent.vertices[0].value = VertexValue::Alias(key(1, 2));
    vec![owner, dependent, triangle(3)]
}

fn assert_only_independent_piece_survives(bytes: &[u8]) {
    let state = inspect(Cursor::new(bytes), Limits::default()).unwrap();
    assert!(state.partial());
    assert!(state.issues.iter().any(|issue| issue.code == Code::Placement));
    let states: Vec<_> = state.pieces.iter().map(|piece| (piece.id.0, piece.state)).collect();
    assert_eq!(
        states,
        [(1, PieceState::Unreadable), (2, PieceState::Rejected), (3, PieceState::Valid)],
    );
    assert_eq!(state.topology.faces.keys().map(|face| face.piece.0).collect::<Vec<_>>(), [3]);
}

#[test]
fn invalid_coordinate_system_rejects_only_dependents() {
    let limits = Limits::default();
    let mut bytes = encode(&dependent_sheet(), limits).unwrap();
    // Reuse the -x direction for the local y axis: the axes no longer form a basis.
    let payload = payload_offset(&bytes, 0);
    bytes[payload + 45] = AxisDirection::NegX.index();
    fix_crcs(&mut bytes, 3);
    assert_only_independent_piece_survives(&bytes);
}

#[test]
fn out_of_domain_conversion_rejects_only_dependents() {
    let limits = Limits::default();
    let mut bytes = encode(&dependent_sheet(), limits).unwrap();
    // Move the origin so owned point (5, 0, 0) lands past the coordinate limit.
    let payload = payload_offset(&bytes, 0);
    bytes[payload + 32..payload + 36].copy_from_slice(&1_000_000_000i32.to_le_bytes());
    fix_crcs(&mut bytes, 3);
    assert_only_independent_piece_survives(&bytes);
}

#[test]
fn api_built_invalid_placement_rejects_only_dependents() {
    let limits = Limits::default();
    let mut owner = triangle(1);
    owner.placement = Placement {
        origin: Point::ZERO,
        axes: [AxisDirection::PosX, AxisDirection::PosX, AxisDirection::PosZ],
    };
    let mut dependent = triangle(2);
    dependent.vertices[0].value = VertexValue::Alias(key(1, 2));
    let independent = triangle(3);
    let topology = inspect_topology(&[&owner, &dependent, &independent], BTreeSet::new(), limits).unwrap();
    assert!(topology.rejected.contains(&PieceId(1)));
    assert!(topology.rejected.contains(&PieceId(2)));
    assert!(!topology.rejected.contains(&PieceId(3)));
    assert_eq!(topology.faces.len(), 1);
    assert!(topology.issues.iter().any(|issue| issue.code == Code::Placement));
}

#[test]
fn identity_placement_keeps_the_original_byte_layout() {
    let limits = Limits::default();
    let bytes = encode(&[triangle(1)], limits).unwrap();
    // 48-byte header, one 64-byte directory row, 32-byte piece header and 24-byte rows.
    assert_eq!(bytes.len(), 48 + 64 + 32 + 3 * 24 + 24);
    let payload = 48 + 64;
    assert_eq!(&bytes[payload + 20..payload + 32], &[0; 12]);

    let mut placed = triangle(2);
    placed.placement = Placement::new(
        Point::new(1, 2, 3),
        [AxisDirection::PosX, AxisDirection::PosY, AxisDirection::PosZ],
    )
    .unwrap();
    let bytes = encode(&[placed], limits).unwrap();
    assert_eq!(bytes.len(), 48 + 64 + 32 + 16 + 3 * 24 + 24);
    assert_eq!(&bytes[payload + 20..payload + 24], &1u32.to_le_bytes());
}
