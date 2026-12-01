//! Boots a domain folder the way `Tools::ModelCheck::Sources#boot` does, reading files only: its
//! bluebooks (and its module folders'), its hecksagons and context maps, and every bluebook those
//! hecksagons attach from the gem or from `vendor/`. Nothing is executed.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::context_map;
use super::model::{Book, System, Wiring};
use crate::ir;
use crate::lex;
use crate::parse;

/// The gem's own `lib/hecks`, where `attaches "Name"` finds a bluebook.
pub struct Gem {
    pub lib: PathBuf,
}

/// The places under `lib/hecks` an attachable bluebook lives (`FrameworkBluebooks::GLOBS`).
const GEM_GLOBS: [(&str, bool); 8] = [
    ("language", true),
    ("grammar/expression.bluebook", false),
    ("tenancy/bluebook", false),
    ("deploy/bluebook", false),
    ("site/bluebook", false),
    ("rails_app/bluebook", false),
    ("tickets/bluebook", false),
    ("bulk/bluebook", false),
];

impl Gem {
    /// The files of the gem bluebook `name`: a framework member's one file, else every file of
    /// the attachable bluebooks whose header names it.
    fn files_of(&self, name: &str) -> Option<Vec<PathBuf>> {
        let members = self.lib.join("framework/bluebook");
        for file in sorted_files(&members, "bluebook") {
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if super::naming::pascal(stem) == name {
                return Some(vec![file]);
            }
        }
        let mut found = Vec::new();
        for (place, recursive) in GEM_GLOBS {
            let path = self.lib.join(place);
            let files = if path.extension().is_some() {
                vec![path]
            } else if recursive {
                recursive_files(&path, "bluebook")
            } else {
                sorted_files(&path, "bluebook")
            };
            found.extend(files);
        }
        found.sort();
        let named: Vec<PathBuf> = found
            .into_iter()
            .filter(|file| header_of(file).as_deref() == Some(name))
            .collect();
        (!named.is_empty()).then_some(named)
    }

    /// Every framework member, by name, with its file.
    pub fn members(&self) -> Vec<(String, PathBuf)> {
        sorted_files(&self.lib.join("framework/bluebook"), "bluebook")
            .into_iter()
            .map(|file| {
                let stem = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                (super::naming::pascal(&stem), file)
            })
            .collect()
    }
}

/// `ModelCheck#bluebook_dir`: the folder's `bluebook/` when it holds bluebooks, else the folder
/// when it does, else nothing.
pub fn bluebook_dir(domain: &Path) -> Option<PathBuf> {
    [domain.join("bluebook"), domain.to_path_buf()]
        .into_iter()
        .find(|dir| !sorted_files(dir, "bluebook").is_empty())
}

/// Boots one named domain.
pub fn boot(domain: &Path, gem: &Gem) -> Result<System, String> {
    let source = bluebook_dir(domain).unwrap_or_else(|| domain.to_path_buf());
    let name = domain
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let (bluebooks, hecksagons, maps) = if source.is_dir() {
        let mut own = sorted_files(&source, "bluebook");
        own.extend(module_files(&source, "bluebook"));
        (
            own,
            sorted_files(&source, "hecksagon"),
            sorted_files(&source, "contextmap"),
        )
    } else {
        let text = source.to_string_lossy().to_string();
        let stem = text.strip_suffix(".bluebook").unwrap_or(&text).to_string();
        let wiring = [
            format!("{stem}.hecksagon"),
            format!("{stem}.ports.hecksagon"),
        ]
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .collect();
        let map: Vec<PathBuf> = std::iter::once(PathBuf::from(format!("{stem}.contextmap")))
            .filter(|path| path.is_file())
            .collect();
        (vec![source.clone()], wiring, map)
    };
    if bluebooks.is_empty() || !bluebooks.iter().all(|file| file.is_file()) {
        return Err(format!(
            "no such domain {}",
            super::naming::inspect(&domain.to_string_lossy())
        ));
    }
    let root = if source.is_dir() {
        source.parent().map(Path::to_path_buf)
    } else {
        None
    };

    let mut boot = Boot {
        gem,
        root,
        system: System {
            name,
            ..System::default()
        },
        folder_wiring: read_all(&hecksagons)?,
    };
    for (book_name, files) in group_by_header(&bluebooks)? {
        boot.load_book(&book_name, &files, &boot.folder_wiring.clone())?;
    }
    for (path, source) in boot.folder_wiring.clone() {
        boot.read_wiring(&path, &source)?;
    }
    for map in maps {
        let text = read(&map)?;
        boot.system
            .maps
            .extend(context_map::parse(&map.to_string_lossy(), &text)?);
    }
    Ok(boot.system)
}

struct Boot<'a> {
    gem: &'a Gem,
    root: Option<PathBuf>,
    system: System,
    folder_wiring: Vec<(String, String)>,
}

impl Boot<'_> {
    /// Parses one bluebook from its files, with the hecksagons whose blocks may give it ports.
    fn load_book(
        &mut self,
        name: &str,
        files: &[PathBuf],
        wiring: &[(String, String)],
    ) -> Result<(), String> {
        let mut loaded: Vec<(String, String)> = files
            .iter()
            .map(|file| Ok((file.to_string_lossy().to_string(), read(file)?)))
            .collect::<Result<_, String>>()?;
        let sentences = loaded
            .iter()
            .any(|(_, text)| crate::sentence::is_sentence_form(text));
        if !sentences {
            loaded.extend(
                wiring
                    .iter()
                    .filter(|(_, text)| names_block(text, name))
                    .cloned(),
            );
        }
        let ir = parse::declaration::parse_bluebook(name, &loaded).map_err(|d| d.to_string())?;
        let mut book = Book {
            ir,
            root_ports: Vec::new(),
            picks: Vec::new(),
        };
        for (path, text) in wiring {
            for (block, attached) in blocks(path, text)? {
                if block == name {
                    book.root_ports.extend(attached.root_ports);
                    book.picks
                        .extend(
                            attached
                                .binds
                                .iter()
                                .filter(|b| b.verb == "ask_via")
                                .map(|b| {
                                    (
                                        b.aggregate.clone().unwrap_or_default(),
                                        b.adapter.clone(),
                                        b.port.clone().unwrap_or_default(),
                                    )
                                }),
                        );
                }
            }
        }
        self.system.books.push(book);
        Ok(())
    }

    /// Merges a hecksagon file's blocks into the wiring, attaching what each block attaches.
    fn read_wiring(&mut self, path: &str, text: &str) -> Result<(), String> {
        for (domain, attached) in blocks(path, text)? {
            let mut names = Vec::new();
            for (attachment, vendored) in &attached.attachments {
                let declared = if *vendored {
                    self.attach_vendored(attachment)?
                } else {
                    self.attach_gem(attachment)?
                };
                if let Some((_, role)) =
                    attached.acts_as.iter().find(|(held, _)| held == attachment)
                {
                    self.act_as(&declared, role);
                }
                names.push(declared);
            }
            for (owner, aggregate, port) in attached.foreign_ports.clone() {
                let held = self
                    .system
                    .books
                    .iter_mut()
                    .find(|book| book.name() == owner)
                    .and_then(|book| book.ir.aggregates.iter_mut().find(|a| a.name == aggregate));
                match held {
                    Some(target) => target.ports.push(port),
                    None => {
                        return Err(format!(
                            "{path}: {owner}::{aggregate} declares no such aggregate — a port needs one to belong to"
                        ))
                    }
                }
            }
            let wiring = self.wiring_mut(&domain);
            wiring.attachments.extend(names);
            wiring.subscriptions.extend(attached.subscriptions);
            wiring.translates.extend(attached.translates);
            wiring.binds.extend(attached.binds);
        }
        Ok(())
    }

    fn wiring_mut(&mut self, domain: &str) -> &mut Wiring {
        if let Some(index) = self.system.wirings.iter().position(|w| w.domain == domain) {
            return &mut self.system.wirings[index];
        }
        let index = self.system.wirings.len();
        self.system.wirings.push(Wiring {
            domain: domain.to_string(),
            ..Wiring::default()
        });
        &mut self.system.wirings[index]
    }

    fn act_as(&mut self, name: &str, role: &str) {
        if let Some(book) = self
            .system
            .books
            .iter_mut()
            .find(|book| book.name() == name)
        {
            for policy in &mut book.ir.policies {
                if policy.acts_as.is_none() {
                    policy.acts_as = Some(role.to_string());
                }
            }
        }
    }

    /// `FrameworkBluebooks.attach!`: the gem bluebook, then its ports file.
    fn attach_gem(&mut self, name: &str) -> Result<String, String> {
        if self.system.book(name).is_some() {
            return Ok(name.to_string());
        }
        let files = self.gem.files_of(name).ok_or_else(|| {
            format!(
                "attaches {}: the gem carries no bluebook of that name",
                super::naming::inspect(name)
            )
        })?;
        let directory = files[0].parent().map(Path::to_path_buf).unwrap_or_default();
        let ports = directory.join(format!("{}.ports.hecksagon", super::naming::snake(name)));
        let is_member = directory.ends_with("framework/bluebook");
        let member_ports = files[0].with_extension("ports.hecksagon");
        let ports = if is_member { member_ports } else { ports };
        let mut wiring = self.folder_wiring.clone();
        if ports.is_file() {
            wiring.insert(0, (ports.to_string_lossy().to_string(), read(&ports)?));
        }
        self.load_book(name, &files, &wiring)?;
        if ports.is_file() {
            self.read_wiring(&ports.to_string_lossy(), &read(&ports)?)?;
        }
        Ok(name.to_string())
    }

    /// `EmbryonautBluebook.load!`: `vendor/embryonaut_bluebooks/<name>/bluebook` under the root.
    fn attach_vendored(&mut self, name: &str) -> Result<String, String> {
        let root = self.root.clone().ok_or_else(|| {
            format!(
                "attaches({}, from: :vendor) needs a root to vendor from",
                super::naming::inspect(name)
            )
        })?;
        let dir = root
            .join("vendor/embryonaut_bluebooks")
            .join(name)
            .join("bluebook");
        let files = sorted_files(&dir, "bluebook");
        let Some(first) = files.first() else {
            return Err(format!(
                "no vendored embryonaut bluebook named {} at {}",
                super::naming::inspect(name),
                dir.display()
            ));
        };
        let declared = header_of(first).unwrap_or_else(|| super::naming::pascal(name));
        if self.system.book(&declared).is_some() {
            return Ok(declared);
        }
        let ports: Vec<PathBuf> = sorted_files(&dir, "hecksagon")
            .into_iter()
            .filter(|path| path.to_string_lossy().ends_with(".ports.hecksagon"))
            .collect();
        let mut wiring = read_all(&ports)?;
        wiring.extend(self.folder_wiring.clone());
        self.load_book(&declared, &files, &wiring)?;
        for (path, text) in read_all(&ports)? {
            self.read_wiring(&path, &text)?;
        }
        Ok(declared)
    }
}

/// Each `Hecks.hecksagon` block of a file: its domain and the wiring facts it declares.
fn blocks(path: &str, text: &str) -> Result<Vec<(String, parse::hecksagon::Attached)>, String> {
    let joined = lex::join_continuations(text);
    let lines = lex::lines(&joined);
    let mut pos = 0usize;
    let mut found = Vec::new();
    while pos < lines.len() {
        let (_, call, _) =
            parse::file::parse_header(path, &lines, &mut pos).map_err(|d| d.to_string())?;
        let name = parse::file::header_name(&call).unwrap_or_default();
        let mut attached = parse::hecksagon::Attached::default();
        let mut discarded = ir::Bluebook {
            name: name.clone(),
            ..ir::Bluebook::default()
        };
        parse::hecksagon::apply(path, &lines, &mut pos, &mut discarded, &mut attached, false)
            .map_err(|d| d.to_string())?;
        found.push((name, attached));
    }
    Ok(found)
}

/// Whether a hecksagon file holds a block for the named bluebook.
fn names_block(text: &str, name: &str) -> bool {
    text.lines().any(|line| {
        line.trim_start()
            .strip_prefix("Hecks.hecksagon")
            .and_then(quoted)
            .is_some_and(|held| held == name)
    })
}

/// The bluebook files grouped by the bluebook their header names, in first-seen order.
fn group_by_header(files: &[PathBuf]) -> Result<Vec<(String, Vec<PathBuf>)>, String> {
    let mut groups: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for file in files {
        let name = header_of(file)
            .ok_or_else(|| format!("{} has no 'Hecks.bluebook \"Name\"' header", file.display()))?;
        match groups.iter_mut().find(|(held, _)| *held == name) {
            Some((_, group)) => group.push(file.clone()),
            None => groups.push((name, vec![file.clone()])),
        }
    }
    Ok(groups)
}

/// The bluebook a file's header names: `Hecks.bluebook "Name"`, or a sentence form's `Domain:`.
pub fn header_of(file: &Path) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("Hecks.bluebook") {
            return quoted(rest);
        }
        if let Some(rest) = trimmed.strip_prefix("Domain:") {
            return Some(rest.trim().trim_end_matches('.').to_string());
        }
    }
    None
}

fn quoted(rest: &str) -> Option<String> {
    let inner = rest.trim_start().strip_prefix('"')?;
    inner.find('"').map(|end| inner[..end].to_string())
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn read_all(paths: &[PathBuf]) -> Result<Vec<(String, String)>, String> {
    paths
        .iter()
        .map(|path| Ok((path.to_string_lossy().to_string(), read(path)?)))
        .collect()
}

/// `Dir.glob(dir/*.ext)`, sorted.
pub fn sorted_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file() && path.extension().and_then(|e| e.to_str()) == Some(extension)
        })
        .collect();
    files.sort();
    files
}

/// `ModuleFolders.files`: `dir/<name>/<name>.ext` for each subfolder.
fn module_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|folder| {
            let name = folder.file_name()?.to_str()?.to_string();
            let file = folder.join(format!("{name}.{extension}"));
            file.is_file().then_some(file)
        })
        .collect();
    files.sort();
    files
}

/// `Dir.glob(dir/**/*.ext)`, sorted.
fn recursive_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    let mut queue = vec![dir.to_path_buf()];
    while let Some(next) = queue.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                queue.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some(extension) {
                found.insert(path);
            }
        }
    }
    found.into_iter().collect()
}
