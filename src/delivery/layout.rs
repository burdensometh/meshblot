use std::io::{self, Write};

use crate::model::{Source, Work};
use crate::wire::Directory;

use super::Output;

struct Span {
    source: Source,
    owners: usize,
}

pub fn write_layout<W: Write>(
    output: &mut Output<W>,
    directory: &Directory,
    work: Work,
) -> io::Result<()> {
    let physical = directory.archive_length;
    let declared = directory.declared_length;
    output.line(format_args!(
        "layout\tv1\tactual={physical}\tdeclared={declared}\tdirectory-end={}\tread={}",
        directory.data_start, work.bytes_read,
    ))?;

    let mut rows: Vec<_> = directory.entries.iter().collect();
    rows.sort_by_key(|row| (row.payload, row.directory_source));
    for row in rows {
        output.line(format_args!(
            "payload\t{}\t{}\trow={}\tclaimed={}\tcrc={:08x}",
            row.id, row.payload, row.directory_source, row.rows, row.checksum,
        ))?;
        for issue in &row.issues {
            output.line(format_args!("issue\t{}\t{}\t{}", issue.code.name(), issue.subject, issue.source))?;
        }
    }

    for span in survey(directory) {
        let role = match span.owners {
            0 => "gap",
            1 => "single",
            _ => "multiple",
        };
        output.line(format_args!("span\t{role}\t{}\tclaims={}", span.source, span.owners))?;
    }
    if declared > physical {
        output.line(format_args!("span\tmissing\t{}", Source::new(physical, declared - physical)))?;
    }
    Ok(())
}

fn survey(directory: &Directory) -> Vec<Span> {
    let start = directory.data_start;
    let end = directory.archive_length;
    let mut points = Vec::with_capacity(directory.entries.len() * 2 + 2);
    points.push((start, 0));
    points.push((end, 0));
    for entry in &directory.entries {
        let stop = entry.payload.end().unwrap_or(u64::MAX);
        let first = entry.payload.offset.max(start);
        let last = stop.min(end);
        if first < last {
            points.push((first, 1));
            points.push((last, -1));
        }
    }
    points.sort_unstable();

    let mut spans = Vec::new();
    let mut previous = start;
    let mut owners = 0isize;
    for (point, effect) in points {
        if point > previous {
            spans.push(Span {
                source: Source::new(previous, point - previous),
                owners: owners as usize,
            });
            previous = point;
        }
        owners += effect;
    }
    spans
}
