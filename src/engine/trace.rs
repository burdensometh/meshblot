use std::collections::BTreeMap;

use crate::model::{Point, Source, VertexKey, VertexValue};

use super::Inspection;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TraceStep {
    pub key: VertexKey,
    pub value: VertexValue,
    pub source: Source,
    pub rejected_piece: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TraceEnd {
    Root { owner: VertexKey, point: Point },
    RejectedRoot { owner: VertexKey, point: Point },
    Missing { key: VertexKey },
    Loop { entry: VertexKey, first_visit: usize },
    Limit { next: VertexKey },
}

#[derive(Debug)]
pub struct Trace {
    pub start: VertexKey,
    pub steps: Vec<TraceStep>,
    pub end: TraceEnd,
}

pub fn trace(inspection: &Inspection, start: VertexKey, limit: usize) -> Trace {
    let mut seen = BTreeMap::new();
    let mut current = start;
    let mut steps = Vec::new();
    let mut rejected = false;
    let end = loop {
        if let Some(&first_visit) = seen.get(&current) {
            break TraceEnd::Loop { entry: current, first_visit };
        }
        if steps.len() >= limit {
            break TraceEnd::Limit { next: current };
        }
        let Some(vertex) = inspection.vertices.get(&current) else {
            break TraceEnd::Missing { key: current };
        };
        let rejected_piece = inspection.topology.rejected.contains(&current.piece);
        rejected |= rejected_piece;
        seen.insert(current, steps.len());
        steps.push(TraceStep {
            key: current,
            value: vertex.value,
            source: vertex.source,
            rejected_piece,
        });
        match vertex.value {
            VertexValue::Alias(next) => current = next,
            VertexValue::Owned(point) => {
                // The end of a chain is reported at its real delivered position.
                let point = inspection
                    .placements
                    .get(&current.piece)
                    .and_then(|placement| placement.apply(point))
                    .unwrap_or(point);
                if rejected {
                    break TraceEnd::RejectedRoot { owner: current, point };
                }
                break TraceEnd::Root { owner: current, point };
            }
        }
    };
    Trace { start, steps, end }
}
