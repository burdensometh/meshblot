use std::io::{Read, Seek};

use crate::model::{Code, Exceeded, Issue, LimitKind, Limits, Piece, Subject, Work};

use super::payload;
use super::reader::Reader;
use super::{crc32, Directory, Entry, ReadError};

#[derive(Debug)]
pub struct PieceRead {
    pub entry: Entry,
    pub decoded: Option<Piece>,
    pub issues: Vec<Issue>,
}

#[derive(Debug)]
pub struct Archive {
    pub directory: Directory,
    pub pieces: Vec<PieceRead>,
    pub work: Work,
}

pub fn read_directory<R: Read + Seek>(input: R, limits: Limits) -> Result<(Directory, Work), ReadError> {
    let mut reader = Reader::open(input, limits)?;
    let directory = Directory::read(&mut reader)?;
    Ok((directory, reader.work()))
}

pub fn read_archive<R: Read + Seek>(input: R, limits: Limits) -> Result<Archive, ReadError> {
    let mut reader = Reader::open(input, limits)?;
    let directory = Directory::read(&mut reader)?;
    let mut rows = 0usize;
    let mut pieces = Vec::with_capacity(directory.entries.len());
    let mut entries: Vec<_> = directory.entries.iter().collect();
    entries.sort_by_key(|entry| (entry.id, entry.directory_source));
    for entry in entries {
        let mut issues = entry.issues.clone();
        let mut decoded = None;
        if issues.is_empty() {
            let observed = rows.saturating_add(entry.rows);
            Exceeded::check(LimitKind::Rows, limits.rows as u64, observed as u64)?;
            rows = observed;
            match read_piece(&mut reader, entry)? {
                Ok(piece) => {
                    reader.add_piece(piece.row_count());
                    decoded = Some(piece);
                }
                Err(issue) => issues.push(issue),
            }
        }
        pieces.push(PieceRead {
            entry: entry.clone(),
            decoded,
            issues,
        });
    }
    Ok(Archive {
        directory,
        pieces,
        work: reader.work(),
    })
}

fn read_piece<R: Read + Seek>(
    reader: &mut Reader<R>,
    entry: &Entry,
) -> Result<Result<Piece, Issue>, ReadError> {
    let bytes = reader.span(entry.payload)?;
    if crc32(&bytes) != entry.checksum {
        return Ok(Err(Issue::new(
            Code::Checksum,
            Subject::Piece(entry.id),
            entry.payload,
            "payload checksum disagrees with the directory",
        )
        .related(entry.directory_source)));
    }
    Ok(payload::decode(&bytes, entry, reader.limits()))
}
