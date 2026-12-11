use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;

use crate::delivery::{AuditOptions, SvgOptions};
use crate::engine::{Expansion, Selector};
use crate::geometry::{Axis, View};
use crate::model::{Bounds, FaceKey, Limits, PieceId, Point, VertexKey, COORDINATE_LIMIT};

pub const HELP: &str = "\
MeshBlot - offline mesh package verification and delivery

USAGE
  meshblot pack RECIPE OUTPUT [--verified]
  meshblot unpack ARCHIVE RECIPE
  meshblot layout ARCHIVE [--output FILE]
  meshblot audit ARCHIVE [--faces] [--no-links] [--no-pieces] [--no-components]
                         [--output FILE]
  meshblot export ARCHIVE OUTPUT [--pieces LIST] [--groups LIST] [--box BOX]
                                 [--mode connected|seeds] [--strict]
  meshblot preview ARCHIVE OUTPUT [selection options] [--view x|y|z|iso]
                                  [--size WIDTHxHEIGHT] [--labels] [--no-seams]
                                  [--strict]
  meshblot strict ARCHIVE [selection options] [--output FILE]
  meshblot stats ARCHIVE [selection options] [--output FILE]
  meshblot stars ARCHIVE [selection options] [--all] [--output FILE]
  meshblot route ARCHIVE FROM_PIECE:FACE TO_PIECE:FACE [--output FILE]
  meshblot partition ARCHIVE DIRECTORY [selection options] [--strict]
  meshblot section ARCHIVE AXIS LEVEL [selection options] [--output FILE]
  meshblot compare BEFORE AFTER [selection options] [--physical] [--output FILE]
  meshblot trace ARCHIVE PIECE:VERTEX [--steps N] [--output FILE]

BOX is minX,minY,minZ:maxX,maxY:maxZ with both endpoints included.
Seed filters combine piece, group and spatial envelope. Connected mode grows
seeds through certified half-edges. File arguments accept native path names.

STRICT FAN PRE-CHECK
  The opt-in strict pre-check finds vertices where several face fans meet only
  through one shared resolved vertex identity. Every edge of those faces stays
  legal, so the ordinary audit accepts them, yet a downstream that takes a
  single fan per vertex must reject them.
    meshblot strict ARCHIVE [selection options]   report the split vertices,
      each fan group with its faces and sources, and every excluded face
      (exit 3 when the selection is rejected)
    meshblot export|preview ARCHIVE OUTPUT --strict
    meshblot partition ARCHIVE DIRECTORY --strict
      run the same pre-check and keep rejected faces out of the output
  Faces are grouped by resolved vertex identity, never by coordinates, so
  pieces with equal owned points but distinct vertex rows stay deliverable.
  Without --strict the audit, selection and delivery rules are unchanged.

BUDGETS
  --archive-bytes N   --piece-bytes N    --read-bytes N
  --max-pieces N      --piece-rows N     --max-rows N
  --alias-steps N      --output-bytes N   --recipe-bytes N
Budget options reduce the compiled-in limits.

EXIT CODES
  0 complete   2 fatal   3 partial or unresolved   4 difference   64 usage
";

#[derive(Debug)]
pub enum Request {
    Help,
    Version,
    Run(Box<Command>),
}

#[derive(Debug)]
pub struct Command {
    pub action: Action,
    pub limits: Limits,
}

#[derive(Debug)]
pub enum Action {
    Pack {
        recipe: PathBuf,
        path: PathBuf,
        verified: bool,
    },
    Unpack { archive: PathBuf, recipe: PathBuf },
    Layout { archive: PathBuf, out: Option<PathBuf> },
    Audit {
        archive: PathBuf,
        out: Option<PathBuf>,
        options: AuditOptions,
    },
    Geometry {
        archive: PathBuf,
        path: PathBuf,
        selector: Selector,
        preview: Option<SvgOptions>,
        strict: bool,
    },
    Strict {
        archive: PathBuf,
        out: Option<PathBuf>,
        selector: Selector,
    },
    Stats {
        archive: PathBuf,
        out: Option<PathBuf>,
        selector: Selector,
    },
    Stars {
        archive: PathBuf,
        out: Option<PathBuf>,
        selector: Selector,
        all: bool,
    },
    Route {
        archive: PathBuf,
        out: Option<PathBuf>,
        start: FaceKey,
        goal: FaceKey,
    },
    Partition {
        archive: PathBuf,
        destination: PathBuf,
        selector: Selector,
        strict: bool,
    },
    Section {
        archive: PathBuf,
        out: Option<PathBuf>,
        axis: Axis,
        level: i32,
        selector: Selector,
    },
    Compare {
        before: PathBuf,
        after: PathBuf,
        out: Option<PathBuf>,
        selector: Selector,
        physical: bool,
    },
    Trace {
        archive: PathBuf,
        out: Option<PathBuf>,
        start: VertexKey,
        steps: usize,
    },
}

static FLAG_NAMES: &[&str] = &[
    "verified", "faces", "no-links", "no-pieces", "no-components", "labels",
    "no-seams", "physical", "all", "strict",
];

#[derive(Default)]
struct Spec {
    positions: Vec<OsString>,
    options: BTreeMap<String, Option<OsString>>,
}

impl Spec {
    fn read(args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut spec = Self::default();
        let mut rest = args.peekable();
        let mut options_enabled = true;
        while let Some(arg) = rest.next() {
            if options_enabled && arg == "--" {
                options_enabled = false;
                continue;
            }
            if let Some(name) = options_enabled
                .then(|| arg.to_str().and_then(|text| text.strip_prefix("--")))
                .flatten()
            {
                let value = if FLAG_NAMES.contains(&name) {
                    None
                } else {
                    let next = rest.next_if(|arg| !arg.to_string_lossy().starts_with("--"));
                    Some(next.ok_or_else(|| format!("--{name} requires a value"))?)
                };
                if spec.options.insert(name.to_owned(), value).is_some() {
                    return Err(format!("--{name} can be supplied only once"));
                }
            } else {
                spec.positions.push(arg);
            }
        }
        Ok(spec)
    }

    fn require_count(&self, command: &str, count: usize) -> Result<(), String> {
        if self.positions.len() != count {
            Err(format!("{command} expects {count} positional arguments"))
        } else {
            Ok(())
        }
    }

    fn path(&self, index: usize) -> PathBuf {
        PathBuf::from(&self.positions[index])
    }

    fn positional(&self, index: usize) -> Result<&str, String> {
        self.positions[index]
            .to_str()
            .ok_or_else(|| format!("argument {} must be valid UTF-8", index + 1))
    }

    fn value(&mut self, name: &str) -> Result<Option<String>, String> {
        self.options
            .remove(name)
            .and_then(|part| part)
            .map(|part| {
                part.into_string()
                    .map_err(|_| format!("--{name} must be valid UTF-8"))
            })
            .transpose()
    }

    fn flag(&mut self, name: &str) -> bool {
        self.options.remove(name).is_some()
    }

    fn out(&mut self) -> Option<PathBuf> {
        self.options.remove("output").flatten().map(PathBuf::from)
    }

    fn smaller(&mut self, name: &str, max: u64) -> Result<u64, String> {
        let Some(text) = self.value(name)? else {
            return Ok(max);
        };
        let value = number::<u64>(&text, name)?;
        if value > max {
            Err(format!("--{name} exceeds {max}"))
        } else {
            Ok(value)
        }
    }

    fn limits(&mut self) -> Result<Limits, String> {
        let default = Limits::default();
        Ok(Limits {
            archive_bytes: self.smaller("archive-bytes", default.archive_bytes)?,
            piece_bytes: self.smaller("piece-bytes", default.piece_bytes)?,
            pieces: self.smaller("max-pieces", default.pieces as u64)? as usize,
            rows_per_piece: self.smaller("piece-rows", default.rows_per_piece as u64)? as usize,
            rows: self.smaller("max-rows", default.rows as u64)? as usize,
            read_bytes: self.smaller("read-bytes", default.read_bytes)?,
            dependency_steps: self.smaller("alias-steps", default.dependency_steps as u64)? as usize,
            output_bytes: self.smaller("output-bytes", default.output_bytes)?,
            recipe_bytes: self.smaller("recipe-bytes", default.recipe_bytes)?,
        })
    }

    fn selector(&mut self) -> Result<Selector, String> {
        let region = self.value("box")?.map(|text| region(&text)).transpose()?;
        let pieces = self.value("pieces")?
            .map(|text| number_list(&text, "piece"))
            .transpose()?
            .unwrap_or_default();
        if pieces.contains(&0) {
            return Err("piece IDs start above zero".to_owned());
        }
        let groups = self.value("groups")?
            .map(|text| number_list(&text, "group"))
            .transpose()?
            .unwrap_or_default();
        let mode = self.value("mode")?;
        let expansion = match mode.as_deref() {
            None | Some("connected") => Expansion::Connected,
            Some("seeds") => Expansion::Seeds,
            Some(other) => return Err(format!("unknown selection mode {other}")),
        };
        Ok(Selector {
            region,
            pieces: pieces.into_iter().map(PieceId).collect(),
            groups,
            expansion,
        })
    }

    fn preview(&mut self) -> Result<SvgOptions, String> {
        let options = SvgOptions::default();
        let size = self.value("size")?.map(|text| dimensions(&text)).transpose()?.unwrap_or(options.size);
        let view = match self.value("view")?.as_deref() {
            Some("iso") => View::Isometric,
            Some(text) => View::Along(axis(text)?),
            None => options.view,
        };
        Ok(SvgOptions {
            size,
            view,
            draw_seams: !self.flag("no-seams"),
            labels: self.flag("labels"),
        })
    }

    fn action(&mut self, name: &str) -> Result<Action, String> {
        match name {
            "pack" => {
                self.require_count(name, 2)?;
                Ok(Action::Pack {
                    recipe: self.path(0),
                    path: self.path(1),
                    verified: self.flag("verified"),
                })
            }
            "unpack" => {
                self.require_count(name, 2)?;
                Ok(Action::Unpack { archive: self.path(0), recipe: self.path(1) })
            }
            "layout" => {
                self.require_count(name, 1)?;
                Ok(Action::Layout { archive: self.path(0), out: self.out() })
            }
            "audit" => {
                self.require_count(name, 1)?;
                Ok(Action::Audit {
                    archive: self.path(0),
                    out: self.out(),
                    options: AuditOptions {
                        pieces: !self.flag("no-pieces"),
                        components: !self.flag("no-components"),
                        faces: self.flag("faces"),
                        links: !self.flag("no-links"),
                    },
                })
            }
            "export" | "preview" => {
                self.require_count(name, 2)?;
                Ok(Action::Geometry {
                    archive: self.path(0),
                    path: self.path(1),
                    selector: self.selector()?,
                    preview: if name == "preview" { Some(self.preview()?) } else { None },
                    strict: self.flag("strict"),
                })
            }
            "strict" => {
                self.require_count(name, 1)?;
                Ok(Action::Strict {
                    archive: self.path(0),
                    out: self.out(),
                    selector: self.selector()?,
                })
            }
            "stats" => {
                self.require_count(name, 1)?;
                Ok(Action::Stats {
                    archive: self.path(0),
                    out: self.out(),
                    selector: self.selector()?,
                })
            }
            "stars" => {
                self.require_count(name, 1)?;
                Ok(Action::Stars {
                    archive: self.path(0),
                    out: self.out(),
                    selector: self.selector()?,
                    all: self.flag("all"),
                })
            }
            "route" => {
                self.require_count(name, 3)?;
                let start = face_address(self.positional(1)?)?;
                let goal = face_address(self.positional(2)?)?;
                Ok(Action::Route { archive: self.path(0), out: self.out(), start, goal })
            }
            "partition" => {
                self.require_count(name, 2)?;
                Ok(Action::Partition {
                    archive: self.path(0),
                    destination: self.path(1),
                    selector: self.selector()?,
                    strict: self.flag("strict"),
                })
            }
            "section" => {
                self.require_count(name, 3)?;
                let level = number(self.positional(2)?, "section level")?;
                if !(-COORDINATE_LIMIT..=COORDINATE_LIMIT).contains(&level) {
                    return Err("section level is outside the coordinate domain".to_owned());
                }
                Ok(Action::Section {
                    archive: self.path(0),
                    axis: axis(self.positional(1)?)?,
                    level,
                    out: self.out(),
                    selector: self.selector()?,
                })
            }
            "compare" => {
                self.require_count(name, 2)?;
                Ok(Action::Compare {
                    before: self.path(0),
                    after: self.path(1),
                    out: self.out(),
                    selector: self.selector()?,
                    physical: self.flag("physical"),
                })
            }
            "trace" => {
                self.require_count(name, 2)?;
                let start = address(self.positional(1)?)?;
                let steps = self.smaller("steps", Limits::default().rows as u64)? as usize;
                Ok(Action::Trace { archive: self.path(0), start, steps, out: self.out() })
            }
            other => Err(format!("unknown command {other}")),
        }
    }
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Request, String> {
    let mut args = args.into_iter();
    let Some(name) = args.next() else {
        return Ok(Request::Help);
    };
    let name = name.to_str().ok_or_else(|| "invalid command name".to_owned())?;
    match name {
        "--help" | "help" | "-h" => Ok(Request::Help),
        "--version" | "version" => Ok(Request::Version),
        name => {
            let mut spec = Spec::read(args)?;
            let limits = spec.limits()?;
            let action = spec.action(name)?;
            if let Some(unused) = spec.options.keys().next() {
                return Err(format!("--{unused} is not supported by {name}"));
            }
            Ok(Request::Run(Box::new(Command { action, limits })))
        }
    }
}

fn number<T: std::str::FromStr>(text: &str, description: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("invalid {description}: {text}"))
}

fn number_list(text: &str, description: &str) -> Result<BTreeSet<u32>, String> {
    text.split(',').map(|value| number(value, description)).collect()
}

fn coordinates(text: &str) -> Result<Point, String> {
    let mut items = text.split(',');
    let mut values = [0; 3];
    for item in &mut values {
        *item = number(items.next().unwrap_or(""), "coordinate")?;
    }
    if items.next().is_some() {
        return Err(format!("expected three coordinates in {text}"));
    }
    Ok(Point::new(values[0], values[1], values[2]))
}

fn region(text: &str) -> Result<Bounds, String> {
    let (min, max) = text.split_once(':').ok_or_else(|| "box must be MIN:MAX".to_owned())?;
    Bounds::new(coordinates(min)?, coordinates(max)?)
        .ok_or_else(|| "box limits are unordered or outside the coordinate domain".to_owned())
}

fn axis(text: &str) -> Result<Axis, String> {
    match text {
        "x" => Ok(Axis::X),
        "y" => Ok(Axis::Y),
        "z" => Ok(Axis::Z),
        _ => Err(format!("unknown axis {text}")),
    }
}

fn address(text: &str) -> Result<VertexKey, String> {
    let (piece, vertex) = text.split_once(':').ok_or_else(|| "expected PIECE:VERTEX".to_owned())?;
    let key = VertexKey::new(PieceId(number(piece, "piece")?), number(vertex, "vertex")?);
    if key.valid() {
        Ok(key)
    } else {
        Err("piece and vertex IDs must be positive".to_owned())
    }
}

fn face_address(text: &str) -> Result<FaceKey, String> {
    let (piece, face) = text.split_once(':').ok_or_else(|| "expected PIECE:FACE".to_owned())?;
    let piece = PieceId(number(piece, "piece")?);
    let face = number(face, "face")?;
    if piece.0 > 0 && face > 0 {
        Ok(FaceKey::new(piece, face))
    } else {
        Err("piece and face IDs must be positive".to_owned())
    }
}

fn dimensions(text: &str) -> Result<[u32; 2], String> {
    let (width, height) = text.split_once('x').ok_or_else(|| "expected WIDTHxHEIGHT".to_owned())?;
    let size = [number(width, "width")?, number(height, "height")?];
    if size.iter().all(|side| (32..=8192).contains(side)) {
        Ok(size)
    } else {
        Err("dimensions must each be in 32..8192".to_owned())
    }
}
