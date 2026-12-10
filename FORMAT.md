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

Rows whose identities collide or whose payload spans overlap are blocked. Legal adjacent spans do not overlap. An individually invalid span can still conflict with another claim on bytes inside the archive. Owned bounds are exact, including owned points that are unused by faces, and are stated in stored piece coordinates before any coordinate system conversion. Pieces containing only alias points leave the bounds absent and write zeros to the coordinate fields. Spatial selection uses the resolved face bounds separately.

## Piece bytes

The 32-byte prefix contains ASCII MBP1, the u32 piece ID, counts for vertex, face and seam rows (u32 each), a u32 flags word and eight reserved zeros. Bit 0 of the flags word marks a following coordinate system record; every other bit stays zero. The detail tables follow the prefix, or the coordinate system record when present, in that order with no gaps. Each row has 24 bytes.

| Table | Row fields, in order |
| --- | --- |
| Vertex | Label u32, tag u32. Tag 0 has x/y/z i32. Tag 1 has piece and label u32 followed by a zero word. The final word is reserved zero for both tags. |
| Face | Label u32, three vertex labels (u32) in winding order, group u32, reserved u32 zero. |
| Seam | Source face u32, source side u8, target side u8, reserved u16 zero, target piece u32, target face u32, eight reserved zero bytes. |

A face refers to local vertex labels, including aliases. Alias chains may traverse pieces and must terminate at an owned point. A coordinate match is separate from an identity match. An explicit seam points to a different piece and uses side 0 for corners 0→1, 1 for 1→2 and 2 for 2→0. Local shared edges are inferred when they use the same root identities in opposite order. Shared cross-piece edges require reciprocal declarations. Their directions and resolved endpoint identities must agree with both underlying face rows. Two reciprocal seam rows are a valid connection. A loop in a chain of aliases cannot produce an owned point.

## Piece coordinate system

With flags bit 0 set, a 16-byte record sits between the 32-byte prefix and the detail tables: 3 × i32 origin, then one byte per local axis naming the signed world axis it maps to (0 = +X, 1 = -X, 2 = +Y, 3 = -Y, 4 = +Z, 5 = -Z), then one reserved zero byte. A piece without the record uses the identity system and its stored coordinates are delivered as written.

    real[axis[i].world] = origin[axis[i].world] + sign[i] * stored[i]   for i in x, y, z

The three axes must name each world axis once and the origin must lie in the coordinate domain. Every owned point, including ones unused by faces, must land inside the domain after conversion. An invalid record or an out-of-domain conversion rejects only its piece; pieces depending on it are rejected as usual and unrelated pieces still deliver geometry. Owned bounds in the directory describe stored coordinates before conversion. Vertex identities, edge proofs and row counts are untouched by the conversion: alias resolution, structural validation, spatial selection and all delivered geometry use the converted real positions of the original root vertices. Two pieces may therefore store the same delivered point under different coordinates, and a reversed axis mirrors the stored winding into the delivered winding.

The baseline uses a piece as the isolation unit. A wrong row, undirected edge with more than two incident faces, degenerate triangle or incorrect seam can reject its piece. A decoded piece that depends on a rejected piece is also rejected. Dependency goes from the piece declaring the reference to the piece it uses. There is no topology proof for unreadable or rejected pieces. Geometry from independently certified pieces remains exportable.

## Text recipe

UTF-8 text begins with meshblot 1. Fields are separated by ASCII whitespace; # introduces a line comment. Every piece ends with end. Each record is one physical line. Detail declarations can be given in any order after the piece declaration. Output made by pack sorts piece IDs, vertex labels, face labels and seam sides. Unpack normalizes the same order.

    meshblot 1
    piece 2
    vertex 1 0 0 0
    vertex 2 4 0 0
    vertex 3 0 4 0
    face 4 1 2 3 0
    end

An alias line uses alias LOCAL_LABEL TARGET_PIECE TARGET_LABEL. A face line uses face FACE_LABEL A B C GROUP. A seam line uses seam FACE SIDE TARGET_PIECE TARGET_FACE TARGET_SIDE. An optional axes line declares the piece coordinate system: axes ORIGIN_X ORIGIN_Y ORIGIN_Z X_AXIS Y_AXIS Z_AXIS, with each axis one of +x, -x, +y, -y, +z, -z naming the world direction of the corresponding local axis. It may appear once per piece; without it the piece uses the identity system. pack writes the binary coordinate system record only for a non-identity system, so recipes without axes lines keep the original byte layout. Structural encoding validates explicit label domains and uniqueness. Coordinates, face and edge ordinals, record locations and corruption classification are verified on read, with topology checks as a separate phase.
