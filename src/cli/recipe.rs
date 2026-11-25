use std::collections::BTreeSet;
use std::fmt;
use std::io::BufRead;

use crate::model::{
    Exceeded, Face, FaceKey, LimitKind, Limits, Piece, PieceId, Point, Seam, Side, Source, Vertex,
    VertexKey, VertexValue,
};

const MAX_LINE: usize = 16 * 1024;

#[derive(Debug)]
pub struct RecipeError {
    line: usize,
    offset: u64,
    detail: String,
}

impl fmt::Display for RecipeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "recipe line {} at {}: {}", self.line, self.offset, self.detail)
    }
}

impl std::error::Error for RecipeError {}

struct Input<R> {
    reader: R,
    next_line: usize,
    used: u64,
    limit: u64,
}

struct Line {
    text: String,
    index: usize,
    source: Source,
}

impl Line {
    fn error(&self, detail: impl Into<String>) -> RecipeError {
        RecipeError {
            line: self.index,
            offset: self.source.offset,
            detail: detail.into(),
        }
    }

    fn words(&self) -> impl Iterator<Item = &str> {
        self.text.split('#').next().unwrap_or("").split_ascii_whitespace()
    }
}

impl<R: BufRead> Input<R> {
    fn error(&self, offset: u64, detail: impl Into<String>) -> RecipeError {
        RecipeError { line: self.next_line, offset, detail: detail.into() }
    }

    fn next(&mut self) -> Result<Option<Line>, RecipeError> {
        let start = self.used;
        let mut bytes = Vec::new();
        loop {
            let input = match self.reader.fill_buf() {
                Ok(input) => input,
                Err(error) => return Err(self.error(start, error.to_string())),
            };
            if input.is_empty() {
                break;
            }
            let end = input.iter().position(|byte| *byte == b'\n');
            let take = end.map_or(input.len(), |index| index + 1);
            if bytes.len() + take > MAX_LINE {
                return Err(self.error(start, "physical line exceeds the maximum size"));
            }
            if let Err(error) = Exceeded::check(
                LimitKind::RecipeBytes,
                self.limit,
                self.used.saturating_add(take as u64),
            ) {
                return Err(self.error(start, error.to_string()));
            }
            bytes.extend_from_slice(&input[..take]);
            self.reader.consume(take);
            self.used += take as u64;
            if end.is_some() {
                break;
            }
        }
        if bytes.is_empty() {
            return Ok(None);
        }

        let text = String::from_utf8(bytes)
            .map_err(|_| self.error(start, "expected a UTF-8 recipe"))?;
        let line = Line {
            text,
            index: self.next_line,
            source: Source::new(start, self.used - start),
        };
        self.next_line += 1;
        Ok(Some(line))
    }
}

#[derive(Default)]
struct Workpiece {
    open: Option<Piece>,
    pieces: Vec<Piece>,
    ids: BTreeSet<PieceId>,
    vertices: BTreeSet<u32>,
    faces: BTreeSet<u32>,
    seams: BTreeSet<(u32, Side)>,
    rows: usize,
}

impl Workpiece {
    fn begin(&mut self, line: &Line, id: PieceId, limits: Limits) -> Result<(), RecipeError> {
        if self.open.is_some() {
            return Err(line.error("finish the current piece before opening another"));
        }
        if !self.ids.insert(id) {
            return Err(line.error(format!("piece {id} was declared twice")));
        }
        Exceeded::check(LimitKind::Pieces, limits.pieces as u64, self.ids.len() as u64)
            .map_err(|error| line.error(error.to_string()))?;
        self.open = Some(Piece::empty(id, line.source));
        Ok(())
    }

    fn end(&mut self, line: &Line) -> Result<(), RecipeError> {
        let Some(mut piece) = self.open.take() else {
            return Err(line.error("end without an open piece"));
        };
        if let Some(end) = line.source.end() {
            piece.source.length = end - piece.source.offset;
        }
        self.pieces.push(piece);
        self.vertices.clear();
        self.faces.clear();
        self.seams.clear();
        Ok(())
    }

    fn append(&mut self, row: Record, line: &Line, limits: Limits) -> Result<(), RecipeError> {
        let piece = self.open.as_mut().ok_or_else(|| line.error("record outside a piece"))?;
        Exceeded::check(LimitKind::Rows, limits.rows as u64, self.rows as u64 + 1)
            .map_err(|error| line.error(error.to_string()))?;
        Exceeded::check(LimitKind::PieceRows, limits.rows_per_piece as u64, piece.row_count() as u64 + 1)
            .map_err(|error| line.error(error.to_string()))?;
        self.rows += 1;

        match row {
            Record::Vertex(label, value) => {
                if !self.vertices.insert(label) {
                    return Err(line.error(format!("vertex {label} was declared twice")));
                }
                piece.vertices.push(Vertex {
                    key: VertexKey::new(piece.id, label),
                    value,
                    source: line.source,
                });
            }
            Record::Face(label, labels, group) => {
                if !self.faces.insert(label) {
                    return Err(line.error(format!("face {label} was declared twice")));
                }
                piece.faces.push(Face {
                    key: FaceKey::new(piece.id, label),
                    labels,
                    group,
                    source: line.source,
                });
            }
            Record::Seam(label, side, goal, far_side) => {
                if !self.seams.insert((label, side)) {
                    return Err(line.error(format!("edge {label}:{} was declared twice", side.index())));
                }
                piece.seams.push(Seam {
                    edge: FaceKey::new(piece.id, label).side(side),
                    target: goal.side(far_side),
                    source: line.source,
                });
            }
        }
        Ok(())
    }
}

enum Record {
    Vertex(u32, VertexValue),
    Face(u32, [u32; 3], u32),
    Seam(u32, Side, FaceKey, Side),
}

struct Operands<'a> {
    line: &'a Line,
    words: Box<dyn Iterator<Item = &'a str> + 'a>,
}

impl<'a> Operands<'a> {
    fn new(line: &'a Line) -> Self {
        Self { line, words: Box::new(line.words()) }
    }

    fn take<T: std::str::FromStr>(&mut self, name: &str) -> Result<T, RecipeError> {
        let word = self.words.next().ok_or_else(|| self.line.error(format!("expected {name}")))?;
        word.parse().map_err(|_| self.line.error(format!("invalid {name}: {word}")))
    }

    fn label(&mut self, name: &str) -> Result<u32, RecipeError> {
        let value = self.take::<u32>(name)?;
        if value == 0 {
            Err(self.line.error(format!("{name} must be positive")))
        } else {
            Ok(value)
        }
    }

    fn side(&mut self) -> Result<Side, RecipeError> {
        Side::from_index(self.take::<u8>("edge slot")?)
            .ok_or_else(|| self.line.error("edge slot must be 0, 1 or 2"))
    }

    fn finish(&mut self) -> Result<(), RecipeError> {
        if let Some(word) = self.words.next() {
            return Err(self.line.error(format!("unexpected operand: {word}")));
        }
        Ok(())
    }
}

pub fn read<R: BufRead>(reader: R, limits: Limits) -> Result<Vec<Piece>, RecipeError> {
    let mut input = Input {
        reader,
        next_line: 1,
        used: 0,
        limit: limits.recipe_bytes,
    };
    let mut product = Workpiece::default();
    let mut header = false;
    while let Some(line) = input.next()? {
        let mut ops = Operands::new(&line);
        let Some(opcode) = ops.words.next() else {
            continue;
        };
        if !header {
            if opcode != "meshblot" || ops.take::<u8>("recipe version")? != 1 {
                return Err(line.error("expected meshblot 1 as the first declaration"));
            }
            ops.finish()?;
            header = true;
            continue;
        }

        match opcode {
            "piece" => {
                let id = PieceId(ops.label("piece ID")?);
                ops.finish()?;
                product.begin(&line, id, limits)?;
            }
            "end" => {
                ops.finish()?;
                product.end(&line)?;
            }
            opcode => {
                let row = record(opcode, &mut ops)?;
                ops.finish()?;
                product.append(row, &line, limits)?;
            }
        }
    }
    if !header {
        return Err(input.error(input.used, "missing meshblot 1 header"));
    }
    if product.open.is_some() {
        return Err(input.error(input.used, "open piece is missing end"));
    }
    Ok(product.pieces)
}

fn record(opcode: &str, args: &mut Operands<'_>) -> Result<Record, RecipeError> {
    match opcode {
        "vertex" => {
            let label = args.label("vertex label")?;
            let point = Point::new(args.take("x")?, args.take("y")?, args.take("z")?);
            if !point.in_domain() {
                return Err(args.line.error("coordinate outside supported domain"));
            }
            Ok(Record::Vertex(label, VertexValue::Owned(point)))
        }
        "alias" => {
            let label = args.label("vertex label")?;
            let owner = PieceId(args.label("target piece")?);
            let vertex = args.label("target vertex")?;
            Ok(Record::Vertex(label, VertexValue::Alias(VertexKey::new(owner, vertex))))
        }
        "face" => {
            let label = args.label("face ID")?;
            let corners = [
                args.label("first corner")?,
                args.label("second corner")?,
                args.label("third corner")?,
            ];
            Ok(Record::Face(label, corners, args.take("surface group")?))
        }
        "seam" => {
            let label = args.label("face ID")?;
            let side = args.side()?;
            let goal = FaceKey::new(PieceId(args.label("target piece")?), args.label("target face")?);
            Ok(Record::Seam(label, side, goal, args.side()?))
        }
        name => Err(args.line.error(format!("unknown declaration {name}"))),
    }
}
