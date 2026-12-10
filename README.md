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

Pieces may declare their own coordinate system: an origin plus a signed world direction for each local axis, including reversal. The same delivered point can then be stored under different coordinates in two pieces. Auditing, spatial selection and every delivered format work on the converted real positions under the original vertex identities, so a joined mesh compares equal no matter how its pieces are placed. fixtures/placed.mbr stores the fixture's exact delivered geometry through two non-identity systems. An invalid system or a conversion that leaves the coordinate domain rejects only its piece and the pieces depending on it; archives without coordinate system records read and write exactly as before.

## Interfaces

| Command | Use |
| --- | --- |
| pack / unpack | Write a canonical package or recover an editable recipe from a structurally complete archive. Add --verified to pack to require a clean topology before publication. |
| layout | Read only the header and directory, list physical spans and overlap claims, and report actual bytes read. |
| audit | Show valid, rejected, and unreadable pieces, component counts, edge proof and problems. Add --faces for face and vertex sources. |
| export / preview | Export OBJ or SVG from a full archive, box, piece list or group list. Preview supports axial or isometric views. |
| partition | Stage an OBJ per selected verified component and a TSV index in a fresh output directory. |
| stats / stars | Measure selected geometry and review connected face fans at real vertex identities. A split fan is an advisory observation. |
| section | Intersect selected triangles with an integer axial plane and emit reduced fractions for points and segments. |
| trace / route | Follow one vertex address to its owner, or find a shortest path of certified adjacency between two faces. |
| compare | Compare selected face identity, positions, groups and links between two archives. Add --physical to include relocation of face and seam records. |

Selection defaults to complete certified components rooted at the seed set. Use --mode seeds for the seed faces alone. The box is a closed intersection with each resolved triangle's three-dimensional axis-aligned envelope. This contract can select a triangle whose envelope meets the window while the triangle itself lies outside. Section reports have separate exact plane semantics. Neither seed filter changes the file-wide structural audit. Owner coordinates are resolved before seeding. Output identifies the owning addresses even if those owners are outside the window.

## Status and limits

- Exit 0 means a complete operation. Layout certifies the framing and checks visible directory claims. Unpack certifies structural completeness and retains every original declaration even if its topology would fail audit.
- Exit 2 indicates a fatal format, resource or I/O failure. Exit 3 indicates a partial archive or an unresolved diagnostic operation. Audit and geometry outputs may be useful with exit 3. A route or direct trace can succeed when an unrelated part of the archive is rejected. Compare prioritizes exit 3 over a detected difference.
- Exit 4 reports differences in a comparison of complete inputs. Exit 64 identifies invalid command usage.
- Global default limits include 128 MiB archive/read/output, 16 MiB per piece, 8,192 pieces, 160,000 rows per piece, 500,000 rows per archive, 2,000,000 alias steps and 64 MiB for recipe text. Command options can lower these limits. Piece-level byte and row limits reject the claimed piece. Directory, aggregate read, total row and alias work failure stop the operation. The reader only allocates bounded windows after checking their requested byte counts.
- Single-file outputs are published through a temporary sibling file. File-output budget errors preserve an existing destination. Partition stages the complete output tree and uses a sibling reservation to serialize cooperating writers. All disk commands assume immutable input for the duration of an operation. TSV sent to stdout may be streamed before a later failure.

Use the Rust APIs in meshblot::wire for structural bytes, meshblot::engine for classification/selection and meshblot::delivery for formats. The crate has no third-party dependencies. See [the format reference](FORMAT.md) for properties relied on by other producers.
