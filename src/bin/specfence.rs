//! `specfence re-lock` — the explicit command that moves a pin, printing what changed first.
//!
//! The runtime never regenerates the catalog and never writes the pin; this binary is the one place a pin
//! moves, and it moves only when asked with `--write`.

use std::path::Path;
use std::process::ExitCode;

use specfence::catalog::{LabelledTool, Pack, Packs, ToolDescriptor};
use specfence::lock::{DocumentError, Lock};
use specfence::relock;

const USAGE: &str = "usage: specfence re-lock --packs <packs.json> [--lock <lock.json>] [--write]";

struct Options {
    packs: String,
    lock: Option<String>,
    write: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::SUCCESS;
    };
    if command == "re-lock" {
        return report(relock(&args[1..]));
    }
    if command == "--help" || command == "-h" {
        eprintln!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    eprintln!("specfence: unknown command {command:?}");
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn report(result: Result<ExitCode, String>) -> ExitCode {
    match result {
        Ok(code) => code,
        Err(message) => {
            eprintln!("specfence: {message}");
            ExitCode::from(2)
        }
    }
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut packs: Option<String> = None;
    let mut lock: Option<String> = None;
    let mut write = false;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        if flag == "--write" {
            write = true;
            continue;
        }
        let value = args
            .get(index)
            .ok_or_else(|| format!("{flag} needs a path"))?
            .clone();
        index += 1;
        if flag == "--packs" {
            packs = Some(value);
        } else if flag == "--lock" {
            lock = Some(value);
        } else {
            return Err(format!("unknown argument {flag:?}"));
        }
    }
    let packs = packs.ok_or("--packs is required")?;
    Ok(Options { packs, lock, write })
}

fn relock(args: &[String]) -> Result<ExitCode, String> {
    let options = parse_options(args)?;
    let packs = read_packs(&options.packs)?;
    let next = Lock::from_labelled(&relabel(&packs))
        .map_err(|error| format!("{}: {}", options.packs, error.code()))?;
    let previous = read_previous(options.lock.as_deref())?;
    let changes = relock::diff(previous.as_ref(), &next);
    for change in &changes {
        println!("{}", change.render());
    }
    if changes.is_empty() {
        println!("no changes");
        return Ok(ExitCode::SUCCESS);
    }
    write_if_asked(options.write, options.lock.as_deref(), &next)
}

fn read_previous(path: Option<&str>) -> Result<Option<Lock>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    match Lock::load(path) {
        Ok(lock) => Ok(Some(lock)),
        // A pin that does not exist yet is the first lock, not an error; a pin that exists and does not
        // parse is an error, because overwriting it would hide corruption.
        Err(DocumentError::Missing { .. }) => Ok(None),
        Err(error) => Err(format!("{path}: {}", error.code())),
    }
}

fn write_if_asked(write: bool, path: Option<&str>, next: &Lock) -> Result<ExitCode, String> {
    let Some(path) = path else {
        if write {
            return Err("--write needs --lock to say which file to write".to_string());
        }
        // A re-lock that changes something but was not asked to write exits non-zero, so a job that runs
        // it without --write fails when the committed pin is stale.
        return Ok(ExitCode::from(1));
    };
    if !write {
        return Ok(ExitCode::from(1));
    }
    let document = serde_json::to_string_pretty(next).map_err(|error| error.to_string())?;
    std::fs::write(path, document).map_err(|error| format!("{path}: {error}"))?;
    println!("wrote {path}");
    Ok(ExitCode::SUCCESS)
}

fn read_packs(path: &str) -> Result<Vec<Pack>, String> {
    let text =
        std::fs::read_to_string(Path::new(path)).map_err(|error| format!("{path}: {error}"))?;
    let packs: Vec<Pack> =
        serde_json::from_str(&text).map_err(|error| format!("{path}: {error}"))?;
    // Validated here so duplicate and conflicting keys are refused before any labelling happens.
    Packs::try_from_packs(&packs).map_err(|error| format!("{path}: {}", error.code()))?;
    Ok(packs)
}

fn relabel(packs: &[Pack]) -> Vec<LabelledTool> {
    let descriptors: Vec<ToolDescriptor> = packs
        .iter()
        .flat_map(|pack| pack.entries.iter())
        .map(|entry| ToolDescriptor {
            artifact_digest: entry.artifact_digest.clone(),
            tool: entry.tool.clone(),
        })
        .collect();
    let resolver = Packs::try_from_packs(packs).expect("the pack set was validated when it was read");
    relock::relabel(&descriptors, &resolver)
}
