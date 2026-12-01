//! `hecks-parse check`: the model check (`Tools::ModelCheck`) over the parsed IR, with nothing
//! booted. Each named domain is read with every bluebook it attaches, checked against the rest
//! of the scan, and reported as `hecks model_check` reports it: a section per domain, a
//! `contexts` section when the contexts' wiring has findings, then the verdict line.

mod context_map;
mod contexts;
mod domain;
mod finding;
mod liveness;
mod load;
mod model;
mod naming;
mod reactions;
mod references;
mod views;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use finding::Finding;

/// The words a domain's names must not be, read from the language's own vocabulary.
#[derive(Debug, Default)]
pub struct Vocabulary {
    pub rust_reserved: Vec<String>,
    pub cargo_reserved: Vec<String>,
    pub required_text: Vec<String>,
}

impl Vocabulary {
    fn read(lib: &Path) -> Self {
        let text = fs::read_to_string(lib.join("language/bluebook/vocabulary.bluebook"))
            .unwrap_or_default();
        Self {
            rust_reserved: one_of(&text, "RustReservedWord"),
            cargo_reserved: one_of(&text, "CargoReservedName"),
            required_text: one_of(&text, "RequiredTextName"),
        }
    }
}

/// The `one_of:` list of the named value object in the vocabulary bluebook.
fn one_of(text: &str, name: &str) -> Vec<String> {
    let marker = format!("value_object \"{name}\"");
    let Some((_, after)) = text.split_once(&marker) else {
        return Vec::new();
    };
    let Some((_, list)) = after.split_once("one_of:") else {
        return Vec::new();
    };
    let body = list.split_once(']').map_or(list, |(inside, _)| inside);
    body.split('"')
        .enumerate()
        .filter(|(index, _)| index % 2 == 1)
        .map(|(_, word)| word.to_string())
        .collect()
}

/// How one run is asked for.
#[derive(Debug, Default)]
pub struct Options {
    pub strict: bool,
    pub domains: Vec<PathBuf>,
    /// The checkout whose `rust/Cargo.toml` says which domains have a Rust target.
    pub root: Option<PathBuf>,
    /// The gem's `lib/hecks`, where attached bluebooks and the vocabulary are read.
    pub lib: PathBuf,
}

/// The report and whether it is clean, or why the check could not run.
pub fn run(options: &Options) -> Result<(String, bool), String> {
    let gem = load::Gem {
        lib: options.lib.clone(),
    };
    let vocabulary = Vocabulary::read(&options.lib);
    let mut systems = Vec::new();
    for domain in &options.domains {
        systems.push(load::boot(domain, &gem)?);
    }
    let providers = authorization_providers(&gem)?;
    let known: Vec<String> = systems
        .iter()
        .flat_map(|s| {
            s.books
                .iter()
                .map(|b| b.name().to_string())
                .chain(s.wirings.iter().map(|w| w.domain.clone()))
        })
        .collect();
    let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for book in systems.iter().flat_map(|s| s.books.iter()) {
        for aggregate in &book.ir.aggregates {
            let list = owners.entry(aggregate.name.clone()).or_default();
            if !list.iter().any(|held| held == book.name()) {
                list.push(book.name().to_string());
            }
        }
    }
    let emitted: Vec<String> = systems
        .iter()
        .flat_map(|s| s.books.iter())
        .flat_map(views::emitted_events)
        .collect();
    let mut report = String::new();
    let mut clean = true;
    for (system, domain) in systems.iter().zip(&options.domains) {
        let _ = writeln!(report, "── {}", system.name);
        let rust_target = options
            .root
            .as_deref()
            .is_some_and(|root| rust_feature(root, &system.name));
        let mut found = Vec::new();
        for book in &system.books {
            let scope = domain::Scope {
                wiring: system.wiring(book.name()),
                known_domains: &known,
                global_emitted: &emitted,
                owners: &owners,
                rust_target,
                strict: options.strict,
                authorization_providers: &providers,
                vocabulary: &vocabulary,
            };
            found.extend(domain::findings(book, &scope));
        }
        let _ = domain;
        let summary = format!(
            "   clean — {} bluebook(s), no dead states, no unreachable protocol steps",
            system.books.len()
        );
        clean &= section(&mut report, &found, &summary);
    }
    let across = contexts::findings(&systems, &owners);
    if !across.is_empty() {
        report.push_str("── contexts\n");
        clean &= section(&mut report, &across, "");
    }
    report.push('\n');
    report.push_str(if clean {
        "No dead states, no unreachable protocol steps.\n"
    } else {
        "THE MODEL HAS FINDINGS.\n"
    });
    Ok((report, clean))
}

/// Prints one section's findings, or its clean line; answers whether it holds no error.
fn section(report: &mut String, found: &[Finding], clean_line: &str) -> bool {
    if found.is_empty() {
        let _ = writeln!(report, "{clean_line}");
        return true;
    }
    let errors = found.iter().filter(|f| f.is_error()).count();
    let _ = writeln!(
        report,
        "   {errors} error(s), {} warning(s)",
        found.len() - errors
    );
    for finding in found {
        let _ = writeln!(report, "     {finding}");
    }
    errors == 0
}

/// Whether `rust/Cargo.toml`'s `[features]` table names the domain (`TargetCapabilities`).
fn rust_feature(root: &Path, name: &str) -> bool {
    let Ok(text) = fs::read_to_string(root.join("rust/Cargo.toml")) else {
        return false;
    };
    let feature = name.to_lowercase();
    let mut inside = false;
    for line in text.lines() {
        if line == "[features]" {
            inside = true;
            continue;
        }
        if inside && line.starts_with('[') {
            return false;
        }
        if inside {
            if let Some(rest) = line.strip_prefix(&feature) {
                let rest = rest.trim_start();
                if let Some(value) = rest.strip_prefix('=') {
                    if value.trim_start().starts_with("[]") {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// The framework members that provide authorization (`Framework.providers_of`), sorted.
fn authorization_providers(gem: &load::Gem) -> Result<Vec<String>, String> {
    let mut providers = Vec::new();
    for (name, file) in gem.members() {
        let text = fs::read_to_string(&file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let declared = load::header_of(&file).unwrap_or_else(|| name.clone());
        let ir = crate::parse::declaration::parse_bluebook(
            &declared,
            &[(file.to_string_lossy().to_string(), text)],
        )
        .map_err(|d| d.to_string())?;
        if ir
            .provides
            .iter()
            .any(|row| row.capability == "authorization")
        {
            providers.push(name);
        }
    }
    providers.sort();
    Ok(providers)
}

/// `hecks-parse check [--strict] [--root <checkout>] [--lib <lib/hecks>] <domain>…`.
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut iter = args.iter();
    let mut lib: Option<PathBuf> = None;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--strict" => options.strict = true,
            "--wait" => {}
            "--profile" => {
                let profile = iter.next().map_or("", String::as_str);
                if profile != "client" {
                    return Err(format!("unknown profile {profile:?} (known: client)"));
                }
            }
            "--root" => options.root = iter.next().map(PathBuf::from),
            "--lib" => lib = iter.next().map(PathBuf::from),
            other if other.starts_with("--profile=") => {
                if other != "--profile=client" {
                    return Err(format!("unknown profile {other:?} (known: client)"));
                }
            }
            other => options
                .domains
                .push(PathBuf::from(other.trim_end_matches('/'))),
        }
    }
    if options.domains.is_empty() {
        return Err("hecks-parse check [--strict] [--root <checkout>] [--lib <lib/hecks>] <domain> [<domain> …]".to_string());
    }
    options.lib = lib
        .or_else(|| options.root.as_ref().map(|root| root.join("lib/hecks")))
        .ok_or("hecks-parse check needs --lib or --root to find the gem's bluebooks")?;
    Ok(options)
}
