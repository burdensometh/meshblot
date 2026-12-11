use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Cursor, Write};
use std::path::Path;

use crate::delivery::{
    partition, publish, write_audit, write_delta, write_layout, write_obj, write_recipe, write_route,
    write_section, write_stars, write_stats, write_strict, write_svg, write_trace, Output,
};
use crate::engine::{compare, inspect, select, trace, Inspection, TraceEnd};
use crate::model::Limits;
use crate::topology::{walk_route, Route};
use crate::wire::{encode, read_archive, read_directory};

use super::options::{Action, Command};
use super::recipe;

type RunResult<T> = Result<T, Box<dyn Error>>;

pub fn execute(command: Command) -> RunResult<u8> {
    let limits = command.limits;
    match command.action {
        Action::Pack { recipe, path, verified } => pack(&recipe, &path, verified, limits),
        Action::Unpack { archive, recipe } => unpack(&archive, &recipe, limits),
        Action::Layout { archive, out } => {
            check_destination(out.as_deref(), &[&archive])?;
            let (directory, work) = read_directory(open_regular(&archive)?, limits)?;
            report(out.as_deref(), limits, |out| write_layout(out, &directory, work))?;
            let incomplete = directory.archive_length != directory.declared_length;
            let invalid = directory.entries.iter().any(|entry| !entry.issues.is_empty());
            Ok(if incomplete || invalid { 3 } else { 0 })
        }
        Action::Audit { archive, out, options } => {
            check_destination(out.as_deref(), &[&archive])?;
            let state = open(&archive, limits)?;
            report(out.as_deref(), limits, |out| write_audit(out, &state, options))?;
            Ok(result(&state))
        }
        Action::Geometry { archive, path, selector, preview, strict } => {
            check_destination(Some(&path), &[&archive])?;
            let state = open(&archive, limits)?;
            let selection = select(&state, selector);
            let (delivery, rejected) = match strict.then(|| selection.strict_precheck()) {
                Some(report) => {
                    let rejected = report.rejected();
                    if rejected {
                        eprintln!(
                            "meshblot: strict pre-check excluded {} face(s) at {} split vertex/vertices; run `meshblot strict` for fan and face sources",
                            report.rejected_face_count(),
                            report.vertices.len(),
                        );
                    }
                    (selection.strict_with(&report), rejected)
                }
                None => (selection, false),
            };
            let bytes = publish(&path, limits.output_bytes, |out| {
                if let Some(options) = preview {
                    write_svg(out, &delivery, options)
                } else {
                    write_obj(out, &delivery)
                }
            })?;
            eprintln!(
                "meshblot: {} seed faces, {} emitted faces, {} face/owner pieces, {} output bytes, {} issue(s)",
                delivery.seeds.len(), delivery.faces.len(), delivery.witnesses.len(),
                bytes, state.issues.len(),
            );
            Ok(if rejected { 3 } else { result(&state) })
        }
        Action::Strict { archive, out, selector } => {
            check_destination(out.as_deref(), &[&archive])?;
            let state = open(&archive, limits)?;
            let selection = select(&state, selector);
            let strict = selection.strict_precheck();
            report(out.as_deref(), limits, |out| write_strict(out, &selection, &strict))?;
            Ok(if strict.rejected() { 3 } else { result(&state) })
        }
        Action::Stats { archive, out, selector } => {
            check_destination(out.as_deref(), &[&archive])?;
            let state = open(&archive, limits)?;
            let selection = select(&state, selector);
            report(out.as_deref(), limits, |out| write_stats(out, &selection))?;
            Ok(result(&state))
        }
        Action::Stars { archive, out, selector, all } => {
            check_destination(out.as_deref(), &[&archive])?;
            let state = open(&archive, limits)?;
            let selection = select(&state, selector);
            report(out.as_deref(), limits, |out| write_stars(out, &selection, all))?;
            Ok(result(&state))
        }
        Action::Route { archive, out, start, goal } => {
            check_destination(out.as_deref(), &[&archive])?;
            let state = open(&archive, limits)?;
            let route = walk_route(&state.topology.faces, &state.topology.edges, start, goal);
            report(out.as_deref(), limits, |out| write_route(out, &route))?;
            Ok(if matches!(route, Route::Found { .. }) { 0 } else { 3 })
        }
        Action::Partition { archive, destination, selector, strict } => {
            let state = open(&archive, limits)?;
            let selection = select(&state, selector);
            let (delivery, rejected) = match strict.then(|| selection.strict_precheck()) {
                Some(report) => {
                    let rejected = report.rejected();
                    if rejected {
                        eprintln!(
                            "meshblot: strict pre-check excluded {} face(s) at {} split vertex/vertices; run `meshblot strict` for fan and face sources",
                            report.rejected_face_count(),
                            report.vertices.len(),
                        );
                    }
                    (selection.strict_with(&report), rejected)
                }
                None => (selection, false),
            };
            let staged = partition(&delivery, &destination, limits.output_bytes)?;
            eprintln!(
                "meshblot: {} files, {} emitted faces, {} output bytes, {} issue(s)",
                staged.files, staged.faces, staged.bytes, state.issues.len(),
            );
            Ok(if rejected { 3 } else { result(&state) })
        }
        Action::Section { archive, out, axis, level, selector } => {
            check_destination(out.as_deref(), &[&archive])?;
            let state = open(&archive, limits)?;
            let selection = select(&state, selector);
            report(out.as_deref(), limits, |out| write_section(out, &selection, axis, level))?;
            Ok(result(&state))
        }
        Action::Compare { before, after, out, selector, physical } => {
            check_destination(out.as_deref(), &[&before, &after])?;
            let left = open(&before, limits)?;
            let right = open(&after, limits)?;
            let before = select(&left, selector.clone());
            let after = select(&right, selector);
            let delta = compare(&before, &after, physical);
            report(out.as_deref(), limits, |out| write_delta(out, &delta))?;
            if delta.before_partial || delta.after_partial {
                Ok(3)
            } else {
                Ok(if delta.changed() { 4 } else { 0 })
            }
        }
        Action::Trace { archive, out, start, steps } => {
            check_destination(out.as_deref(), &[&archive])?;
            let inspection = open(&archive, limits)?;
            let direct = trace(&inspection, start, steps);
            report(out.as_deref(), limits, |out| write_trace(out, &direct))?;
            Ok(if matches!(direct.end, TraceEnd::Root { .. }) { 0 } else { 3 })
        }
    }
}

fn pack(recipe_file: &Path, target: &Path, verified: bool, limits: Limits) -> RunResult<u8> {
    check_destination(Some(target), &[recipe_file])?;
    let recipe = BufReader::new(open_regular(recipe_file)?);
    let pieces = recipe::read(recipe, limits)?;
    let encoded = encode(&pieces, limits)?;
    if verified {
        let result = inspect(Cursor::new(&encoded), limits)?;
        if result.partial() {
            for issue in &result.issues {
                eprintln!("{issue}");
            }
            return Ok(3);
        }
    }
    let amount = publish(target, limits.output_bytes, |output| output.write_all(&encoded))?;
    eprintln!("meshblot: {} pieces, {amount} archive bytes", pieces.len());
    Ok(0)
}

fn unpack(archive_path: &Path, target: &Path, limits: Limits) -> RunResult<u8> {
    check_destination(Some(target), &[archive_path])?;
    let archive = read_archive(open_regular(archive_path)?, limits)?;
    if archive.directory.archive_length != archive.directory.declared_length
        || archive.pieces.iter().any(|row| row.decoded.is_none())
    {
        for issue in archive.pieces.iter().flat_map(|row| &row.issues) {
            eprintln!("{issue}");
        }
        eprintln!("meshblot: incomplete archive cannot be unpacked as a complete recipe");
        return Ok(3);
    }
    let pieces = archive.pieces.iter().filter_map(|row| row.decoded.as_ref());
    publish(target, limits.output_bytes, |output| write_recipe(output, pieces))?;
    Ok(0)
}

fn open(path: &Path, limits: Limits) -> RunResult<Inspection> {
    let file = open_regular(path)?;
    inspect(file, limits).map_err(|error| format!("{}: {error}", path.display()).into())
}

fn open_regular(path: &Path) -> RunResult<File> {
    let wrap = |error| format!("{}: {error}", path.display());
    let meta = fs::metadata(path).map_err(wrap)?;
    if !meta.is_file() {
        return Err(format!("{}: expected a regular file", path.display()).into());
    }
    File::open(path).map_err(|error| wrap(error).into())
}

fn result(inspection: &Inspection) -> u8 {
    if inspection.partial() { 3 } else { 0 }
}

fn check_destination(destination: Option<&Path>, inputs: &[&Path]) -> RunResult<()> {
    let Some(destination) = destination else {
        return Ok(());
    };
    if let Ok(canonical) = fs::canonicalize(destination) {
        for input in inputs {
            if canonical == fs::canonicalize(input)? {
                return Err(format!("{}: output also names an input", destination.display()).into());
            }
        }
    }
    Ok(())
}

fn report<F>(path: Option<&Path>, limits: Limits, emit: F) -> io::Result<()>
where
    F: FnOnce(&mut Output<&mut dyn Write>) -> io::Result<()>,
{
    if let Some(path) = path {
        publish(path, limits.output_bytes, |file| {
            let mut output = Output::new(file as &mut dyn Write, limits.output_bytes);
            emit(&mut output)?;
            output.finish()?;
            Ok(())
        })?;
    } else {
        let stdout = io::stdout();
        let mut buffer = BufWriter::new(stdout.lock());
        let mut output = Output::new(&mut buffer as &mut dyn Write, limits.output_bytes);
        emit(&mut output)?;
        output.finish()?;
    }
    Ok(())
}
