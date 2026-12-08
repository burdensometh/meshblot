use std::io::Cursor;

use meshblot::delivery::{write_delta, Output};
use meshblot::engine::{compare, inspect, select, Change, Delta, Inspection, MissingSide, Selector};
use meshblot::model::{
    Face, FaceKey, Limits, Piece, PieceId, Point, Side, Source, Vertex, VertexKey, VertexValue,
};
use meshblot::wire::encode;

const AT: Source = Source::new(0, 0);

fn limits() -> Limits {
    Limits::default()
}

fn key(piece: u32, label: u32) -> VertexKey {
    VertexKey::new(PieceId(piece), label)
}

fn triangle(piece: u32) -> Piece {
    let mut result = Piece::empty(PieceId(piece), AT);
    for (label, point) in [(1, Point::ZERO), (2, Point::new(5, 0, 0)), (3, Point::new(0, 5, 0))] {
        result.vertices.push(Vertex { key: key(piece, label), value: VertexValue::Owned(point), source: AT });
    }
    result.faces.push(Face { key: FaceKey::new(result.id, 9), labels: [1, 2, 3], group: 34, source: AT });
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
    left.seams.push(meshblot::model::Seam { edge: first, target: second, source: AT });
    right.seams.push(meshblot::model::Seam { edge: second, target: first, source: AT });
    vec![left, right, triangle(3)]
}

fn aliased_dependent() -> Vec<Piece> {
    // Base triangle A(0,0) B(4,0) C(0,4). After the edit its corners become
    // collinear, so the face is degenerate and piece 2 is rejected. The helper
    // resolves one corner through an alias into piece 2 but has its own valid
    // geometry, so its only failure is the dependency.
    let base = triangle(2);
    let mut helper = Piece::empty(PieceId(3), AT);
    for (label, value) in [
        (1, VertexValue::Alias(key(2, 1))),
        (2, VertexValue::Owned(Point::new(20, 0, 0))),
        (3, VertexValue::Owned(Point::new(20, 5, 0))),
    ] {
        helper.vertices.push(Vertex { key: key(3, label), value, source: AT });
    }
    helper.faces.push(Face {
        key: FaceKey::new(PieceId(3), 9),
        labels: [1, 2, 3],
        group: 34,
        source: AT,
    });
    vec![base, helper, triangle(4)]
}

fn archive(pieces: &[Piece]) -> Vec<u8> {
    encode(pieces, limits()).unwrap()
}

/// Flip a payload byte of the given directory row while leaving its checksum
/// intact. The piece becomes unreadable at that exact source span.
fn corrupt_payload(bytes: &mut [u8], entry_index: usize) {
    let entry = 48 + entry_index * 64;
    let start = u64::from_le_bytes(bytes[entry + 8..entry + 16].try_into().unwrap()) as usize;
    bytes[start + 1] ^= 0x5a;
}

fn selection(input: Vec<u8>) -> Inspection {
    inspect(Cursor::new(input), limits()).unwrap()
}

fn run(before: &[u8], after: &[u8]) -> Delta {
    let left = selection(before.to_vec());
    let right = selection(after.to_vec());
    let selector = Selector::default();
    compare(&select(&left, selector.clone()), &select(&right, selector), false)
}

fn render(delta: &Delta) -> String {
    let mut bytes = Vec::new();
    write_delta(&mut Output::new(&mut bytes, 1 << 20), delta).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn complete_pair_keeps_the_existing_report_and_names_a_proven_removal() {
    let before = archive(&[triangle(1), triangle(2), triangle(3)]);
    let after = archive(&[triangle(1), triangle(3)]);
    let delta = run(&before, &after);

    assert!(!delta.before_partial && !delta.after_partial);
    assert!(!delta.has_pending());
    assert_eq!(delta.unchanged, 2);
    assert_eq!(delta.faces.len(), 1);
    let removal = &delta.faces[0];
    assert_eq!(removal.face, FaceKey::new(PieceId(2), 9));
    assert_eq!(removal.kind, Change::Removed);
    assert!(removal.before_at.is_some() && removal.after_at.is_none());

    let report = render(&delta);
    assert!(report.starts_with("compare\tv1\tbefore=3\tafter=2\tunchanged=2\tfaces=1\tlinks=0"));
    assert!(report.contains("face\t2:9\tremoved\tbefore=472+24\tafter=-\tgroup=false\tidentity=false\tpoints=false"));
    assert!(!report.lines().any(|line| line.starts_with("pending")));
}

#[test]
fn unreadable_neighbor_leaves_faces_and_the_seam_pending_with_raw_evidence() {
    let before = archive(&seam_pair());
    let mut after = before.clone();
    corrupt_payload(&mut after, 1);

    let delta = run(&before, &after);
    assert!(!delta.changed(), "the damaged side proves no difference");
    assert!(delta.has_pending());
    assert_eq!(delta.pending_face_count(), 2);
    assert_eq!(delta.pending_links.len(), 1);

    let neighbour = delta
        .pending_faces
        .iter()
        .find(|pending| pending.face == FaceKey::new(PieceId(1), 9))
        .expect("the face whose neighbor is unreadable");
    assert_eq!(neighbour.candidate, Change::Removed);
    assert_eq!(neighbour.missing_from, MissingSide::After);
    assert!(!neighbour.causes.is_empty(), "a pending face must cite raw evidence");
    assert!(
        neighbour.causes.iter().all(|cause| cause.source.length > 0),
        "every cause must cover real bytes",
    );
    assert!(neighbour.causes.iter().any(|cause| cause.detail.contains("unavailable")));

    let unreadable = delta
        .pending_faces
        .iter()
        .find(|pending| pending.face == FaceKey::new(PieceId(2), 9))
        .expect("the unreadable piece's face");
    assert_eq!(unreadable.piece.code(), "unreadable");
    assert!(unreadable.causes.iter().any(|cause| cause.detail.contains("checksum")));
    assert!(
        unreadable.causes.iter().any(|cause| cause.related.is_some()),
        "the failing span should point back at the directory claim",
    );

    let link = &delta.pending_links[0];
    assert_eq!(link.left.face, FaceKey::new(PieceId(1), 9));
    assert_eq!(link.right.face, FaceKey::new(PieceId(2), 9));
    assert_eq!(link.candidate, Change::Removed);
    assert_eq!(link.missing_from, MissingSide::After);
    assert_eq!(link.endpoints.len(), 2);
    assert!(link.endpoints.iter().any(|endpoint| endpoint.piece.code() == "unreadable"));

    let report = render(&delta);
    assert!(report.contains("pending\tfaces=2\tlinks=1"));
    assert!(report.contains("pending-face\t1:9\tremoved\tmissing=after\tpiece=rejected"));
    assert!(report.contains("pending-face\t2:9\tremoved\tmissing=after\tpiece=unreadable"));
    assert!(report.contains("pending-cause\tface\t2:9\t"));
}

#[test]
fn local_corruption_and_a_proven_change_share_one_comparison() {
    let mut before = seam_pair();
    let intact = seam_pair();
    before[2].faces[0].group = 99;

    let before_bytes = archive(&before);
    let mut after_bytes = archive(&intact);
    corrupt_payload(&mut after_bytes, 1);

    let delta = run(&before_bytes, &after_bytes);

    let changed = delta
        .faces
        .iter()
        .find(|change| change.face == FaceKey::new(PieceId(3), 9))
        .expect("a healthy piece still reports its group change");
    assert_eq!(changed.kind, Change::Modified);
    assert!(changed.group_changed);
    assert!(!changed.identity_changed && !changed.point_changed);

    assert_eq!(delta.pending_face_count(), 2);
    assert!(delta.has_pending());
    assert!(delta.changed());
    assert!(!delta.before_partial && delta.after_partial);
}

#[test]
fn dependency_rejection_cites_the_alias_row_that_had_to_be_verified() {
    let before = archive(&aliased_dependent());
    let mut damaged = triangle(2);
    // Collapse two corners onto the origin so the base face has zero area and is
    // rejected; the helper aliases into it and must follow.
    damaged.vertices[1].value = VertexValue::Owned(Point::ZERO);
    damaged.vertices[2].value = VertexValue::Owned(Point::ZERO);
    let after = archive(&[damaged, aliased_dependent()[1].clone(), triangle(4)]);

    let delta = run(&before, &after);
    assert!(delta.has_pending());
    assert_eq!(delta.pending_face_count(), 2);

    let dependent = delta
        .pending_faces
        .iter()
        .find(|pending| pending.face == FaceKey::new(PieceId(3), 9))
        .expect("the dependent face");
    assert_eq!(dependent.piece.code(), "rejected");
    assert_eq!(dependent.missing_from, MissingSide::After);
    let alias = dependent
        .causes
        .iter()
        .find(|cause| cause.detail.contains("depends on rejected piece 2"))
        .expect("dependency cause");
    assert!(alias.source.length > 0, "the alias row is named by byte span");

    let base = delta
        .pending_faces
        .iter()
        .find(|pending| pending.face == FaceKey::new(PieceId(2), 9))
        .expect("the rejected base face");
    assert!(base.causes.iter().all(|cause| cause.source.length > 0));
    assert!(base.causes.iter().any(|cause| cause.detail.contains("zero area")));
}

#[test]
fn the_missing_side_names_the_damaged_archive_when_it_is_the_before_side() {
    let intact = archive(&seam_pair());
    let mut damaged = intact.clone();
    corrupt_payload(&mut damaged, 0);

    let delta = run(&damaged, &intact);
    assert!(delta.has_pending());
    assert_eq!(delta.pending_face_count(), 2);

    let unreadable = delta
        .pending_faces
        .iter()
        .find(|pending| pending.face == FaceKey::new(PieceId(1), 9))
        .expect("the face the damaged side cannot supply");
    assert_eq!(unreadable.candidate, Change::Added);
    assert_eq!(unreadable.missing_from, MissingSide::Before);
    assert_eq!(unreadable.piece.code(), "unreadable");

    let dependent = delta
        .pending_faces
        .iter()
        .find(|pending| pending.face == FaceKey::new(PieceId(2), 9))
        .expect("the dependent face on the damaged side");
    assert_eq!(dependent.candidate, Change::Added);
    assert_eq!(dependent.missing_from, MissingSide::Before);
    assert_eq!(dependent.piece.code(), "rejected");

    let report = render(&delta);
    assert!(report.contains("pending-face\t1:9\tadded\tmissing=before\tpiece=unreadable"));
    assert!(report.contains("pending-face\t2:9\tadded\tmissing=before\tpiece=rejected"));
}

#[test]
fn an_absence_proven_by_a_valid_piece_is_not_pending() {
    let before = archive(&[triangle(1), triangle(2)]);
    let mut after_piece = triangle(2);
    after_piece.faces.clear();
    let after = archive(&[triangle(1), after_piece]);

    let delta = run(&before, &after);
    assert!(!delta.has_pending());
    assert_eq!(delta.faces.len(), 1);
    assert_eq!(delta.faces[0].face, FaceKey::new(PieceId(2), 9));
    assert_eq!(delta.faces[0].kind, Change::Removed);
    assert!(!delta.after_partial, "an empty valid piece is a certified absence");
}
