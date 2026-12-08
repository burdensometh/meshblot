use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use meshblot::delivery::{partition_preflight, write_preflight, Output};
use meshblot::engine::{inspect, Selector};
use meshblot::model::{
    Code, Face, FaceKey, Limits, Piece, PieceId, Point, Seam, Side, Source, Vertex, VertexKey,
    VertexValue,
};
use meshblot::preflight::{RejectReason, Verdict};
use meshblot::wire::{encode, read_archive};

const AT: Source = Source::new(0, 0);

fn v(piece: u32, label: u32, x: i32, y: i32, z: i32) -> Vertex {
    Vertex {
        key: VertexKey::new(PieceId(piece), label),
        value: VertexValue::Owned(Point::new(x, y, z)),
        source: AT,
    }
}

fn alias(piece: u32, label: u32, target_piece: u32, target_label: u32) -> Vertex {
    Vertex {
        key: VertexKey::new(PieceId(piece), label),
        value: VertexValue::Alias(VertexKey::new(PieceId(target_piece), target_label)),
        source: AT,
    }
}

fn face(piece: u32, label: u32, labels: [u32; 3], group: u32) -> Face {
    Face {
        key: FaceKey::new(PieceId(piece), label),
        labels,
        group,
        source: AT,
    }
}

fn seam(
    piece: u32,
    face_label: u32,
    side: Side,
    target_piece: u32,
    target_face: u32,
    target_side: Side,
) -> Seam {
    Seam {
        edge: FaceKey::new(PieceId(piece), face_label).side(side),
        target: FaceKey::new(PieceId(target_piece), target_face).side(target_side),
        source: AT,
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "meshblot-preflight-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Piece 10 holds two disconnected surfaces: face 1 claims a cross-piece seam
/// to piece 20 whose return declaration is absent; face 2 is an independent
/// triangle that must be salvaged.  Piece 20 is the un-witnessed counterpart.
fn mixed_piece_fixture() -> Vec<Piece> {
    let mut left = Piece::empty(PieceId(10), AT);
    left.vertices = vec![
        v(10, 1, 0, 0, 0),
        v(10, 2, 5, 0, 0),
        v(10, 3, 0, 5, 0),
        v(10, 4, 10, 10, 0),
        v(10, 5, 15, 10, 0),
        v(10, 6, 10, 15, 0),
    ];
    left.faces = vec![
        face(10, 1, [1, 2, 3], 7),
        face(10, 2, [4, 5, 6], 9),
    ];
    left.seams = vec![seam(10, 1, Side::First, 20, 2, Side::First)];

    let mut right = Piece::empty(PieceId(20), AT);
    right.vertices = vec![
        alias(20, 1, 10, 2),
        alias(20, 2, 10, 1),
        v(20, 3, 4, -4, 2),
    ];
    right.faces = vec![face(20, 2, [1, 2, 3], 7)];
    // No reciprocal seam on purpose.

    let mut spare = Piece::empty(PieceId(30), AT);
    spare.vertices = vec![
        v(30, 1, -8, 0, 0),
        v(30, 2, -3, 0, 0),
        v(30, 3, -8, 5, 0),
    ];
    spare.faces = vec![face(30, 9, [1, 2, 3], 0)];

    vec![left, right, spare]
}

#[test]
fn preflight_distinguishes_partial_and_marks_bad_edges_with_identity_and_position() {
    let limits = Limits::default();
    let bytes = encode(&mixed_piece_fixture(), limits).unwrap();
    let state = inspect(Cursor::new(&bytes), limits).unwrap();
    let pf = state.preflight();

    assert_eq!(pf.verdict, Verdict::Partial);
    assert_eq!(pf.rejected.keys().copied().collect::<Vec<_>>(), vec![
        FaceKey::new(PieceId(10), 1),
        FaceKey::new(PieceId(20), 2),
    ]);
    assert_eq!(pf.rejected[&FaceKey::new(PieceId(10), 1)].reason, RejectReason::BadEdge);
    assert_eq!(pf.rejected[&FaceKey::new(PieceId(20), 2)].reason, RejectReason::BadEdge);
    assert!(pf.rejected[&FaceKey::new(PieceId(10), 1)].codes.contains(&Code::MissingSeam));
    assert!(pf.rejected[&FaceKey::new(PieceId(10), 1)].codes.contains(&Code::SeamPair));

    // Original physical position must be the decoded face record span.
    let archive = read_archive(Cursor::new(&bytes), limits).unwrap();
    let decoded_10 = archive
        .pieces
        .iter()
        .find(|row| row.entry.id == PieceId(10))
        .unwrap()
        .decoded
        .as_ref()
        .unwrap();
    let original = decoded_10.faces.iter().find(|f| f.key.label == 1).unwrap();
    assert_eq!(pf.rejected[&original.key].source, original.source);
    assert_eq!(original.source.length, 24);

    // The independent surface inside the same piece and the unrelated piece
    // are accepted; the faulted faces are not.
    assert!(pf.accepted.contains_key(&FaceKey::new(PieceId(10), 2)));
    assert!(pf.accepted.contains_key(&FaceKey::new(PieceId(30), 9)));
    assert!(!pf.accepted.contains_key(&FaceKey::new(PieceId(10), 1)));
    assert!(!pf.accepted.contains_key(&FaceKey::new(PieceId(20), 2)));

    let piece_10 = pf.piece(PieceId(10)).unwrap();
    assert_eq!(piece_10.verdict, meshblot::preflight::PieceVerdict::Partial);
    assert!(piece_10.boundary_confirmed);
    assert_eq!((piece_10.declared_faces, piece_10.accepted_faces, piece_10.rejected_faces), (2, 1, 1));
    assert_eq!(pf.piece(PieceId(20)).unwrap().verdict, meshblot::preflight::PieceVerdict::Rejected);

    let surface_ids: Vec<FaceKey> = pf.surfaces.iter().map(|s| s.id).collect();
    assert_eq!(surface_ids, vec![
        FaceKey::new(PieceId(10), 2),
        FaceKey::new(PieceId(30), 9),
    ]);
    assert!(pf.surfaces.iter().all(|s| !s.members.contains(&FaceKey::new(PieceId(10), 1))));

    // The legacy piece-level topology keeps its coarse isolation contract.
    assert_eq!(
        state.topology.faces.keys().copied().collect::<Vec<_>>(),
        vec![FaceKey::new(PieceId(30), 9)],
    );

    // The TSV report carries the three-way header and annotated rows.
    let mut report = Vec::new();
    {
        let mut output = Output::new(&mut report, limits.output_bytes);
        write_preflight(&mut output, &state).unwrap();
        output.finish().unwrap();
    }
    let text = String::from_utf8(report).unwrap();
    let src_10_1 = pf.rejected[&FaceKey::new(PieceId(10), 1)].source;
    let src_20_2 = pf.rejected[&FaceKey::new(PieceId(20), 2)].source;
    assert!(text.contains("preflight\tv1\tpartial\t"));
    assert!(text.contains("piece\t10\tpartial\tboundary=confirmed\tfaces=2\taccepted=1\trejected=1"));
    assert!(text.contains(&format!(
        "rejected\t10:1\t{src_10_1}\tbad-edge\tcodes=missing-seam,seam-pair\t"
    )));
    assert!(text.contains(&format!(
        "rejected\t20:2\t{src_20_2}\tbad-edge\tcodes=seam-pair\t"
    )));
    assert!(text.contains("surface\t10:2\tfaces=1\tpieces=10\t"));
}

#[test]
fn partition_delivers_only_passed_surfaces_and_writes_preflight_report() {
    let limits = Limits::default();
    let bytes = encode(&mixed_piece_fixture(), limits).unwrap();
    let state = inspect(Cursor::new(&bytes), limits).unwrap();
    let root = temp_dir("mixed");
    let dir = root.join("parts");

    let report = partition_preflight(&state, &Selector::default(), &dir, limits.output_bytes).unwrap();
    assert_eq!(report.status, Verdict::Partial);
    assert_eq!(report.surfaces, 2);
    assert_eq!(report.faces, 2);
    assert_eq!(report.rejected_faces, 2);

    assert!(dir.join("component-10-2.obj").is_file());
    assert!(dir.join("component-30-9.obj").is_file());
    assert!(dir.join("preflight.tsv").is_file());
    assert!(dir.join("index.tsv").is_file());
    assert!(!dir.join("component-10-1.obj").exists());
    assert!(!dir.join("component-20-2.obj").exists());

    let obj_10_2 = fs::read_to_string(dir.join("component-10-2.obj")).unwrap();
    assert_eq!(obj_10_2.lines().filter(|l| l.starts_with("f ")).count(), 1);
    assert!(obj_10_2.contains("# face 10:2 @"));
    assert!(obj_10_2.contains("v 10 10 0"));

    let index = fs::read_to_string(dir.join("index.tsv")).unwrap();
    assert!(index.starts_with("partition\tv1\tpartial\tcomponents=2\tfaces=2\trejected=2\tunreadable=0"));
    assert!(index.contains("component\t10:2\tcomponent-10-2.obj\tfaces=1\t"));
    assert!(index.contains("component\t30:9\tcomponent-30-9.obj\tfaces=1\t"));

    let preflight = fs::read_to_string(dir.join("preflight.tsv")).unwrap();
    assert!(preflight.contains("rejected\t10:1\t") && preflight.contains("bad-edge"));
    assert!(preflight.contains("rejected\t20:2\t") && preflight.contains("bad-edge"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dependency_face_is_marked_but_unrelated_surface_in_same_piece_survives() {
    let limits = Limits::default();
    let mut pieces = mixed_piece_fixture();
    // Remove the unrelated piece 30 from the shared fixture and reuse its id
    // for a dependent piece whose face 1 aliases the bad piece 10.
    pieces.retain(|piece| piece.id != PieceId(30));
    let mut dependent = Piece::empty(PieceId(30), AT);
    dependent.vertices = vec![
        alias(30, 1, 10, 1),
        v(30, 2, 9, 9, 0),
        v(30, 3, 9, 0, 9),
        v(30, 4, 20, 20, 0),
        v(30, 5, 25, 20, 0),
        v(30, 6, 20, 25, 0),
    ];
    dependent.faces = vec![
        face(30, 1, [1, 2, 3], 0),
        face(30, 2, [4, 5, 6], 0),
    ];
    pieces.push(dependent);

    let bytes = encode(&pieces, limits).unwrap();
    let state = inspect(Cursor::new(&bytes), limits).unwrap();
    let pf = state.preflight();

    let dependent_bad = &pf.rejected[&FaceKey::new(PieceId(30), 1)];
    assert_eq!(dependent_bad.reason, RejectReason::BadDependency);
    assert!(dependent_bad.codes.contains(&Code::Dependency));
    assert_eq!(dependent_bad.source.length, 24);
    assert!(pf.rejected.contains_key(&FaceKey::new(PieceId(10), 1)));
    assert!(pf.rejected.contains_key(&FaceKey::new(PieceId(20), 2)));

    // The dependent piece's own unrelated surface passes on its own.
    assert!(pf.accepted.contains_key(&FaceKey::new(PieceId(30), 2)));
    assert!(pf.accepted.contains_key(&FaceKey::new(PieceId(10), 2)));
    let surface_ids: Vec<FaceKey> = pf.surfaces.iter().map(|s| s.id).collect();
    assert_eq!(surface_ids, vec![
        FaceKey::new(PieceId(10), 2),
        FaceKey::new(PieceId(30), 2),
    ]);

    let root = temp_dir("dependency");
    let dir = root.join("parts");
    let report =
        partition_preflight(&state, &Selector::default(), &dir, limits.output_bytes).unwrap();
    assert_eq!(report.status, Verdict::Partial);
    assert_eq!(report.surfaces, 2);
    assert!(dir.join("component-30-2.obj").is_file());
    assert!(dir.join("component-10-2.obj").is_file());
    assert!(!dir.join("component-30-1.obj").exists());
    let preflight = fs::read_to_string(dir.join("preflight.tsv")).unwrap();
    assert!(preflight.contains("rejected\t30:1\t") && preflight.contains("bad-dependency"));
    let _ = fs::remove_dir_all(&root);

    // A piece selector narrows delivery to the surviving dependent surface.
    let root_selected = temp_dir("dependency-select");
    let dir_selected = root_selected.join("parts");
    let selector = Selector {
        pieces: [PieceId(30)].into_iter().collect(),
        ..Selector::default()
    };
    let selected =
        partition_preflight(&state, &selector, &dir_selected, limits.output_bytes).unwrap();
    assert_eq!(selected.surfaces, 1);
    assert_eq!(selected.faces, 1);
    assert!(dir_selected.join("component-30-2.obj").is_file());
    assert!(!dir_selected.join("component-10-2.obj").exists());
    let _ = fs::remove_dir_all(&root_selected);
}

#[test]
fn unconfirmable_record_boundaries_reject_the_whole_shard() {
    let limits = Limits::default();
    let mut one = Piece::empty(PieceId(7), AT);
    one.vertices = vec![v(7, 1, 0, 0, 0), v(7, 2, 5, 0, 0), v(7, 3, 0, 5, 0)];
    one.faces = vec![face(7, 1, [1, 2, 3], 0)];
    let mut bytes = encode(&[one], limits).unwrap();
    bytes.pop(); // physical truncation: the payload span no longer fits

    let state = inspect(Cursor::new(&bytes), limits).unwrap();
    let pf = state.preflight();
    assert_eq!(pf.verdict, Verdict::Unreadable);
    assert!(pf.unreadable.contains(&PieceId(7)));
    let row = pf.piece(PieceId(7)).unwrap();
    assert_eq!(row.verdict, meshblot::preflight::PieceVerdict::Unreadable);
    assert!(!row.boundary_confirmed);
    assert!(pf.accepted.is_empty());
    assert!(pf.rejected.is_empty());

    let root = temp_dir("unreadable");
    let dir = root.join("parts");
    let report = partition_preflight(&state, &Selector::default(), &dir, limits.output_bytes).unwrap();
    assert_eq!(report.status, Verdict::Unreadable);
    assert_eq!(report.surfaces, 0);
    assert_eq!(report.faces, 0);
    assert_eq!(report.files, 2); // index.tsv + preflight.tsv only
    assert!(dir.join("preflight.tsv").is_file());
    assert!(dir.join("index.tsv").is_file());
    assert_eq!(fs::read_dir(&dir).unwrap().filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "obj")).count(), 0);
    let index = fs::read_to_string(dir.join("index.tsv")).unwrap();
    assert!(index.starts_with("partition\tv1\tunreadable\tcomponents=0\tfaces=0\t"));
    let preflight = fs::read_to_string(dir.join("preflight.tsv")).unwrap();
    assert!(preflight.contains("preflight\tv1\tunreadable\t"));
    assert!(preflight.contains("piece\t7\tunreadable\tboundary=unconfirmed\t"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_preflight_and_partition_expose_the_three_way_contract() {
    let bin = env!("CARGO_BIN_EXE_meshblot");
    let dir = temp_dir("cli");
    let archive = dir.join("scenario.mb");
    let bytes = encode(&mixed_piece_fixture(), Limits::default()).unwrap();
    fs::write(&archive, bytes).unwrap();

    let preflight = Command::new(bin)
        .arg("preflight")
        .arg(&archive)
        .output()
        .unwrap();
    assert_eq!(preflight.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&preflight.stdout);
    assert!(stdout.contains("preflight\tv1\tpartial\t"));
    assert!(stdout.contains("rejected\t10:1\t") && stdout.contains("bad-edge"));
    assert!(stdout.contains("rejected\t20:2\t") && stdout.contains("bad-edge"));

    let out_dir = dir.join("parts");
    let partition = Command::new(bin)
        .arg("partition")
        .arg(&archive)
        .arg(&out_dir)
        .output()
        .unwrap();
    assert_eq!(partition.status.code(), Some(3));
    assert!(out_dir.join("component-10-2.obj").is_file());
    assert!(out_dir.join("component-30-9.obj").is_file());
    assert!(out_dir.join("preflight.tsv").is_file());
    assert!(!out_dir.join("component-10-1.obj").exists());

    // A clean archive is a complete success through the same command.
    let clean = dir.join("clean.mb");
    let mut clean_piece = Piece::empty(PieceId(1), AT);
    clean_piece.vertices = vec![v(1, 1, 0, 0, 0), v(1, 2, 4, 0, 0), v(1, 3, 0, 4, 0)];
    clean_piece.faces = vec![face(1, 9, [1, 2, 3], 0)];
    fs::write(&clean, encode(&[clean_piece], Limits::default()).unwrap()).unwrap();
    let clean_dir = dir.join("clean-parts");
    let ok = Command::new(bin)
        .arg("partition")
        .arg(&clean)
        .arg(&clean_dir)
        .output()
        .unwrap();
    assert_eq!(ok.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&ok.stderr));
    let clean_index = fs::read_to_string(clean_dir.join("index.tsv")).unwrap();
    assert!(clean_index.starts_with("partition\tv1\tusable\t"));
    let _ = fs::remove_dir_all(&dir);
}
