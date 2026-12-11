# MBLOT1 and recipe reference

Numbers in an MBLOT1 file are little-endian. IDs and labels are positive unsigned 32-bit integers. Labels are scoped to a piece and need not be contiguous. Surface groups are unsigned 32-bit integers and may be zero. Coordinates are signed 32-bit integers in [-1,000,000,000, 1,000,000,000]. File ranges use byte offsets from the beginning of the file and half-open spans. A CRC uses the IEEE CRC-32 polynomial through a reflected input, initially all ones and complemented after the last byte.

## Global header (48 bytes)

| Offset | Value |
| --- | --- |
| 0 | 8 bytes, ASCII MBLOT1 followed by CR and LF |
| 8 | u16 format version 1 |
| 10 | u16 header length 48 |
| 12 | u16 directory row length 64 |
| 14 | u16 reserved zero |
| 16 | u64 declared total length |
| 24 | u64 directory offset 48 |
| 32 | u32 directory row count |
| 36 | u32 CRC of the directory bytes |
| 40 | u64 reserved zero |

Invalid global framing or a directory with a failed checksum is fatal. A complete verified directory can locate pieces retained by a truncated file. Bytes beyond the declared end cause a global format error. With a shorter physical file, missing tail bytes and affected payloads are reported. Gaps between claims are allowed. There is no default meaning for unclaimed bytes.

## Directory rows (64 bytes)

| Offset | Value |
| --- | --- |
| 0 | u32 piece ID |
| 4 | u32 flags, bit 0 says owned bounds are present |
| 8 | u64 payload start |
| 16 | u64 payload length |
| 24 | u32 payload CRC |
| 28 | u32 total number of payload detail rows |
| 32, 44 | 3 × i32 each, inclusive minimum and maximum coordinates over owned points |
| 56 | u64 reserved zero |

Rows whose identities collide or whose payload spans overlap are blocked. Legal adjacent spans do not overlap. An individually invalid span can still conflict with another claim on bytes inside the archive. Owned bounds are exact, including owned points that are unused by faces. Pieces containing only alias points leave the bounds absent and write zeros to the coordinate fields. Spatial selection uses the resolved face bounds separately.

## Piece bytes

The 32-byte prefix contains ASCII MBP1, the u32 piece ID, counts for vertex, face and seam rows (u32 each) and twelve reserved zeros. The detail tables follow in that order with no gaps. Each row has 24 bytes.

| Table | Row fields, in order |
| --- | --- |
| Vertex | Label u32, tag u32. Tag 0 has x/y/z i32. Tag 1 has piece and label u32 followed by a zero word. The final word is reserved zero for both tags. |
| Face | Label u32, three vertex labels (u32) in winding order, group u32, reserved u32 zero. |
| Seam | Source face u32, source side u8, target side u8, reserved u16 zero, target piece u32, target face u32, eight reserved zero bytes. |

A face refers to local vertex labels, including aliases. Alias chains may traverse pieces and must terminate at an owned point. A coordinate match is separate from an identity match. An explicit seam points to a different piece and uses side 0 for corners 0→1, 1 for 1→2 and 2 for 2→0. Local shared edges are inferred when they use the same root identities in opposite order. Shared cross-piece edges require reciprocal declarations. Their directions and resolved endpoint identities must agree with both underlying face rows. Two reciprocal seam rows are a valid connection. A loop in a chain of aliases cannot produce an owned point.

The baseline uses a piece as the isolation unit. A wrong row, undirected edge with more than two incident faces, degenerate triangle or incorrect seam can reject its piece. A decoded piece that depends on a rejected piece is also rejected. Dependency goes from the piece declaring the reference to the piece it uses. There is no topology proof for unreadable or rejected pieces. Geometry from independently certified pieces remains exportable.

The optional strict fan pre-check is a separate, opt-in phase. It groups the faces at every resolved vertex identity into edge-connected fans. A vertex with more than one fan, or with one irregular fan, is a split star: each edge around it is still legal, so the ordinary rules accept the pieces, but the downstream single-fan contract cannot. The pre-check rejects every face of every group at such a vertex and repeats until no remaining vertex is rejected, because removing a face can split another fan. Fan membership uses resolved vertex identities, not coordinates, so pieces whose owned points coincide but whose vertex rows are distinct are never merged. The default audit, selection and export rules do not run this phase.

## Text recipe

UTF-8 text begins with meshblot 1. Fields are separated by ASCII whitespace; # introduces a line comment. Every piece ends with end. Each record is one physical line. Detail declarations can be given in any order after the piece declaration. Output made by pack sorts piece IDs, vertex labels, face labels and seam sides. Unpack normalizes the same order.

    meshblot 1
    piece 2
    vertex 1 0 0 0
    vertex 2 4 0 0
    vertex 3 0 4 0
    face 4 1 2 3 0
    end

An alias line uses alias LOCAL_LABEL TARGET_PIECE TARGET_LABEL. A face line uses face FACE_LABEL A B C GROUP. A seam line uses seam FACE SIDE TARGET_PIECE TARGET_FACE TARGET_SIDE. Structural encoding validates explicit label domains and uniqueness. Coordinates, face and edge ordinals, record locations and corruption classification are verified on read, with topology checks as a separate phase.
