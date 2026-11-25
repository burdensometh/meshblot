use std::collections::BTreeMap;
use std::io::{Read, Seek};

use crate::model::{Bounds, Code, Exceeded, Issue, LimitKind, PieceId, Point, Source, Subject};

use super::bytes::{Bytes, Window};
use super::layout::{Header, ENTRY, HAS_BOUNDS, HEADER, PIECE_HEADER};
use super::reader::Reader;
use super::{crc32, ReadError};

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: PieceId,
    pub directory_source: Source,
    pub payload: Source,
    pub checksum: u32,
    pub rows: usize,
    pub owned_bounds: Option<Bounds>,
    pub issues: Vec<Issue>,
}

impl Entry {
    pub(super) fn for_write(
        id: PieceId,
        payload: Source,
        checksum: u32,
        rows: usize,
        owned_bounds: Option<Bounds>,
    ) -> Self {
        Self {
            id,
            directory_source: Source::new(0, 0),
            payload,
            checksum,
            rows,
            owned_bounds,
            issues: Vec::new(),
        }
    }

    fn decode(row: &mut Window<'_>, source: Source) -> Option<Self> {
        let id = PieceId(row.u32()?);
        let flags = row.u32()?;
        let offset = row.u64()?;
        let length = row.u64()?;
        let checksum = row.u32()?;
        let rows = usize::try_from(row.u32()?).ok()?;
        let min = Point::new(row.i32()?, row.i32()?, row.i32()?);
        let max = Point::new(row.i32()?, row.i32()?, row.i32()?);
        let mut entry = Self {
            id,
            directory_source: source,
            payload: Source::new(offset, length),
            checksum,
            rows,
            owned_bounds: None,
            issues: Vec::new(),
        };

        if id.0 == 0 || row.zero(8).is_none() || flags & !HAS_BOUNDS != 0 {
            entry.add(Code::Directory, "zero piece ID or nonzero reserved fields", None);
        }
        if flags & HAS_BOUNDS != 0 {
            entry.owned_bounds = Bounds::new(min, max);
            if entry.owned_bounds.is_none() {
                entry.add(Code::BadBounds, "invalid owned coordinate bounds", None);
            }
        } else if min != Point::ZERO || max != Point::ZERO {
            entry.add(Code::BadBounds, "empty owned bounds must be encoded as zeros", None);
        }
        Some(entry)
    }

    fn add(&mut self, code: Code, detail: &str, related: Option<Source>) {
        let mut issue = Issue::new(code, Subject::Piece(self.id), self.directory_source, detail);
        issue.related = related;
        self.issues.push(issue);
    }

    pub(super) fn write(&self, output: &mut Bytes) {
        output.u32(self.id.0);
        output.u32(if self.owned_bounds.is_some() { HAS_BOUNDS } else { 0 });
        output.u64(self.payload.offset);
        output.u64(self.payload.length);
        output.u32(self.checksum);
        output.u32(self.rows as u32);
        let bounds = self.owned_bounds.unwrap_or(Bounds::ZERO);
        for coordinate in [bounds.min(), bounds.max()].into_iter().flat_map(Point::values) {
            output.i32(coordinate);
        }
        output.zero(8);
    }
}

#[derive(Clone, Debug)]
pub struct Directory {
    pub entries: Vec<Entry>,
    pub archive_length: u64,
    pub declared_length: u64,
    pub data_start: u64,
}

impl Directory {
    pub(super) fn read<R: Read + Seek>(reader: &mut Reader<R>) -> Result<Self, ReadError> {
        let bytes_read = reader.length().min(HEADER as u64);
        let header = reader.span(Source::new(0, bytes_read))?;
        let header = Header::read(&header)?;
        Exceeded::check(
            LimitKind::Pieces,
            reader.limits().pieces as u64,
            header.count as u64,
        )?;
        let length = (header.count as u64) * ENTRY as u64;
        let directory_source = Source::new(HEADER as u64, length);
        let data_start = HEADER as u64 + length;
        if header.declared_bytes < data_start || reader.length() < data_start {
            return Err(directory_error(directory_source, "file ends before the complete directory"));
        }
        if reader.length() > header.declared_bytes {
            return Err(directory_error(
                directory_source,
                "physical file extends past the declared archive end",
            ));
        }
        let directory = reader.span(directory_source)?;
        if crc32(&directory) != header.directory_crc {
            return Err(directory_error(directory_source, "directory checksum mismatch"));
        }

        let mut table = Window::new(&directory, directory_source.offset);
        let mut entries = Vec::with_capacity(header.count);
        for _ in 0..header.count {
            let (source, mut row) = table
                .row(ENTRY)
                .ok_or_else(|| directory_error(directory_source, "incomplete row"))?;
            let mut parsed = Entry::decode(&mut row, source)
                .ok_or_else(|| directory_error(source, "incomplete directory fields"))?;
            let span = parsed.payload;
            if span.offset < data_start
                || span.length < PIECE_HEADER as u64
                || !span.end().is_some_and(|end| end <= reader.length())
            {
                parsed.add(Code::PieceSpan, "payload lies outside readable data", Some(span));
            }
            if span.length > reader.limits().piece_bytes {
                parsed.add(Code::Limit, "piece byte budget exceeded", Some(span));
            }
            if parsed.rows > reader.limits().rows_per_piece {
                parsed.add(Code::Limit, "piece row budget exceeded", Some(span));
            }
            entries.push(parsed);
        }

        mark_duplicates(&mut entries);
        mark_overlaps(&mut entries, data_start, header.declared_bytes);
        Ok(Self {
            entries,
            archive_length: reader.length(),
            declared_length: header.declared_bytes,
            data_start,
        })
    }
}

fn directory_error(source: Source, detail: &str) -> ReadError {
    ReadError::Format(Issue::new(Code::Directory, Subject::Archive, source, detail))
}

fn mark_duplicates(entries: &mut [Entry]) {
    let mut groups: BTreeMap<PieceId, Vec<usize>> = BTreeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        groups.entry(entry.id).or_default().push(index);
    }
    for indexes in groups.values().filter(|indexes| indexes.len() > 1) {
        for (position, index) in indexes.iter().copied().enumerate() {
            let witness = if position == 0 { indexes[1] } else { indexes[0] };
            let source = entries[witness].directory_source;
            entries[index].add(Code::DuplicatePiece, "ambiguous piece identity", Some(source));
        }
    }
}

fn mark_overlaps(entries: &mut [Entry], data_start: u64, declared_bytes: u64) {
    let mut spans: Vec<_> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let end = row.payload.end().unwrap_or(u64::MAX);
            let start = row.payload.offset.max(data_start);
            let end = end.min(declared_bytes);
            (start < end).then_some((start, end, index))
        })
        .collect();
    spans.sort_unstable();
    let mut largest: Option<(u64, usize)> = None;
    let mut witnesses = BTreeMap::new();
    for (start, end, index) in spans {
        if let Some((previous_end, previous)) = largest {
            if start < previous_end {
                witnesses.entry(index).or_insert(previous);
                witnesses.entry(previous).or_insert(index);
            }
            if end <= previous_end {
                continue;
            }
        }
        largest = Some((end, index));
    }
    for (index, witness) in witnesses {
        let other = entries[witness].directory_source;
        entries[index].add(Code::Overlap, "physical payload intervals overlap", Some(other));
    }
}
