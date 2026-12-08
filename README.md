# MeshBlot

MeshBlot checks and delivers segmented triangle meshes stored in the synthetic MBLOT1 format. It proves cross-piece adjacency from both pieces and from the resolved vertex identities. Unrelated pieces can still produce geometry when an archive contains a damaged piece. The library and command line use the same decoder and topology checks.

## Build and try a mesh

    cargo build --locked --offline
    target/debug/meshblot pack fixtures/joined.mbr sheet.mb --verified
    target/debug/meshblot audit sheet.mb --faces
    target/debug/meshblot export sheet.mb window.obj --pieces 10 --box 0,3,0:0,3,0
    target/debug/meshblot partition sheet.mb mesh-parts
    sh scripts/smoke.sh target/debug/meshblot

The fixture has a cross-piece seam between faces 10:1 and 20:2, and an independent face 30:1 with precisely the same coordinates as 10:1. The narrow window starts at 10:1 and exports 20:2 through the reciprocal seam. Restricting seeds by piece keeps 30:1 out of the selected component. OBJ comments name each face, root point, and accepted seam, and carry their source offsets and lengths.

## Interfaces

| Command | Use |
| --- | --- |
| pack / unpack | Write a canonical package or recover an editable recipe from a structurally complete archive. Add --verified to pack to require a clean topology before publication. |
| layout | Read only the header and directory, list physical spans and overlap claims, and report actual bytes read. |
| audit | Show valid, rejected, and unreadable pieces, component counts, edge proof and problems. Add --faces for face and vertex sources. |
| export / preview | Export OBJ or SVG from a full archive, box, piece list or group list. Preview supports axial or isometric views. |
| partition | Stage an OBJ per independently verifiable preflight surface and a TSV index in a fresh output directory, plus `preflight.tsv`. Only faces that pass prevalidation are delivered; disconnected surfaces inside a piece that contains a rejected face are retained. A piece whose record boundaries cannot be confirmed is rejected as a whole and contributes no faces. |
| preflight | File-wide face-level prevalidation (`meshblot preflight ARCHIVE [--output FILE]`, aliases `precheck`/`prevalidate`): three-way verdict `usable` / `partial` / `unreadable`, per-piece boundary status and counts, surfaces, and annotated rejected faces with original `PIECE:LABEL` identity and record source `offset+length` and class `bad-edge`, `dangling-vertex`, `bad-dependency` or `degenerate`. |
| stats / stars | Measure selected geometry and review connected face fans at real vertex identities. A split fan is an advisory observation. |
| section | Intersect selected triangles with an integer axial plane and emit reduced fractions for points and segments. |
| trace / route | Follow one vertex address to its owner, or find a shortest path of certified adjacency between two faces. |
| compare | Compare selected face identity, positions, groups and links between two archives. Add --physical to include relocation of face and seam records. |

Selection defaults to complete certified components rooted at the seed set. Use --mode seeds for the seed faces alone. The box is a closed intersection with each resolved triangle's three-dimensional axis-aligned envelope. This contract can select a triangle whose envelope meets the window while the triangle itself lies outside. Section reports have separate exact plane semantics. Neither seed filter changes the file-wide structural audit. Owner coordinates are resolved before seeding. Output identifies the owning addresses even if those owners are outside the window.

## Prevalidation and partition delivery

The legacy audit keeps a piece as the isolation unit: any topology fault in a piece withholds every face of that piece from the certified component graph. Prevalidation (`meshblot::preflight`, or `meshblot::preflight::preflight(&inspection)` / `Inspection::preflight()`) refines the verdict to individual faces and to the surfaces they form through certified adjacency:

- `usable`: every declared face in the archive passes.
- `partial`: some faces are rejected but at least one independently verifiable surface remains.
- `unreadable`: record boundaries cannot be confirmed for the scope (framing, directory claims, checksum or row decoding), or no face remains deliverable. The affected piece is rejected as a whole; face-level salvage is not attempted for it.

Each rejected face is reported by its original identity (`PIECE:LABEL`) and its original physical position (the face row `offset+length` source) with one class: `bad-edge` (missing reciprocal seam witness, direction mismatch, non-manifold pair or unavailable neighbor), `dangling-vertex` (an unresolved alias corner or alias cycle), `bad-dependency` (the face's alias chain or seam reaches a piece the prevalidation rejected) or `degenerate` (zero area after resolution). The report TSV uses row kinds `preflight` (three-way header), `piece` (per-shard verdict, `boundary=confirmed|unconfirmed`, counts and issue codes), `surface` (delivered connected surfaces) and `rejected` (annotated faces).

`meshblot partition` stages one `component-PIECE-FACE.obj` per preflight surface containing only accepted faces, the same `index.tsv` summary (now carrying `status`, rejected and unreadable counts) and the file-wide `preflight.tsv` report. A disconnected clean surface inside a piece that also contains a rejected face is delivered under its own component file. Selection options still narrow which surfaces are seeded and emitted; the preflight report itself always covers the whole file. The command exits 0 for a fully usable archive and 3 when the archive is partial or unreadable, while still publishing the staged tree. The coarse `Inspection::topology` piece-level classification and the `audit` output are unchanged and remain the file-wide structural audit.

## Status and limits

- Exit 0 means a complete operation. Layout certifies the framing and checks visible directory claims. Unpack certifies structural completeness and retains every original declaration even if its topology would fail audit.
- Exit 2 indicates a fatal format, resource or I/O failure. Exit 3 indicates a partial archive or an unresolved diagnostic operation. Audit and geometry outputs may be useful with exit 3. A route or direct trace can succeed when an unrelated part of the archive is rejected. Compare prioritizes exit 3 over a detected difference.
- Exit 4 reports differences in a comparison of complete inputs. Exit 64 identifies invalid command usage.
- Global default limits include 128 MiB archive/read/output, 16 MiB per piece, 8,192 pieces, 160,000 rows per piece, 500,000 rows per archive, 2,000,000 alias steps and 64 MiB for recipe text. Command options can lower these limits. Piece-level byte and row limits reject the claimed piece. Directory, aggregate read, total row and alias work failure stop the operation. The reader only allocates bounded windows after checking their requested byte counts.
- Single-file outputs are published through a temporary sibling file. File-output budget errors preserve an existing destination. Partition stages the complete output tree and uses a sibling reservation to serialize cooperating writers. All disk commands assume immutable input for the duration of an operation. TSV sent to stdout may be streamed before a later failure.

Use the Rust APIs in meshblot::wire for structural bytes, meshblot::engine for classification/selection and meshblot::delivery for formats. meshblot::preflight exposes the face-level verdict types and `Inspection::preflight()`; `meshblot::delivery::partition_preflight` stages the preflight-driven partition tree. The crate has no third-party dependencies. See [the format reference](FORMAT.md) for properties relied on by other producers.
