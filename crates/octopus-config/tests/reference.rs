//! Checks the doc comments of the configuration structs, the source of the
//! configuration reference: every key is described, and a default stated in
//! a comment is the real one.
//!
//! The structs are read as text, line by line, which works because
//! `rustfmt` fixes their layout: one `pub <name>: <type>,` per line. In a
//! comment, "Default: `<TOML value>`." and "Required." fill a column of
//! their own; an optional key needs neither.

use std::collections::HashMap;

use octopus_config::layering::EnvKey;
use octopus_config::{ConfigError, ExecutorConfig, SchedulerConfig, executor, scheduler};

const COMMON: &str = include_str!("../src/common.rs");
const AUTH: &str = include_str!("../src/auth.rs");

/// Environment variables, as `from_toml` takes them.
type Env = Vec<(String, String)>;

/// What a process needs for this test.
struct Process {
    name: &'static str,
    /// The sources that define its structs.
    sources: [&'static str; 3],
    root: &'static str,
    keys: Vec<EnvKey>,
    /// Exactly the required keys, plus an empty `[storage.s3]`, whose
    /// defaults apply only when it exists.
    minimal: &'static str,
    /// A file that sets every key.
    full: &'static str,
    /// Loads a file and returns the `Debug` text of the configuration.
    load: fn(&str, Env) -> Result<String, ConfigError>,
}

fn processes() -> [Process; 2] {
    [
        Process {
            name: "scheduler",
            sources: [include_str!("../src/scheduler.rs"), COMMON, AUTH],
            root: "SchedulerConfig",
            keys: scheduler::keys(),
            minimal: "catalog.path = '/c'\nhistory.event_log_dir = '/h'\n[storage.s3]\n",
            full: include_str!("../src/scheduler/full.toml"),
            load: |text, env| SchedulerConfig::from_toml(text, env).map(|c| format!("{c:?}")),
        },
        Process {
            name: "executor",
            sources: [include_str!("../src/executor.rs"), COMMON, AUTH],
            root: "ExecutorConfig",
            keys: executor::keys(),
            minimal: "cluster.scheduler_url = 'http://s:50050'\n\
                      data.work_dir = '/w'\ndata.spill_dir = '/s'\n[storage.s3]\n",
            full: include_str!("../src/executor/full.toml"),
            load: |text, env| ExecutorConfig::from_toml(text, env).map(|c| format!("{c:?}")),
        },
    ]
}

/// A struct of the sources: its doc comment and its fields.
struct Struct {
    doc: String,
    fields: Vec<Field>,
}

struct Field {
    name: String,
    /// The type without `Option<...>`.
    ty: String,
    optional: bool,
    doc: String,
}

/// One key of the reference.
struct Key {
    /// The dotted path; `auth.users[].name` for a key of an array entry.
    path: String,
    /// The third column: a TOML value in backticks, `required`, or `not set`.
    default: String,
    description: String,
}

/// A `[table]` of the file with the keys directly in it.
struct Section {
    /// Empty for the keys above the first table.
    path: String,
    doc: String,
    keys: Vec<Key>,
}

/// Every struct in `source`, by name.
fn structs(source: &str) -> HashMap<String, Struct> {
    let mut found = HashMap::new();
    let mut doc = String::new();
    let mut open: Option<(String, Struct)> = None;
    for line in source.lines() {
        let text = line.trim();
        if let Some(comment) = text.strip_prefix("///") {
            doc.push_str(comment.strip_prefix(' ').unwrap_or(comment));
            doc.push('\n');
        } else if text.starts_with("#[") {
            // Attributes stand between a comment and its item.
        } else if let Some(name) = text
            .strip_prefix("pub struct ")
            .and_then(|rest| rest.strip_suffix(" {"))
        {
            let doc = std::mem::take(&mut doc);
            let fields = Vec::new();
            open = Some((name.to_owned(), Struct { doc, fields }));
        } else if let (Some((_, current)), Some((name, ty))) = (
            &mut open,
            text.strip_prefix("pub ")
                .and_then(|rest| rest.strip_suffix(','))
                .and_then(|rest| rest.split_once(": ")),
        ) {
            let inner = ty.strip_prefix("Option<").and_then(|t| t.strip_suffix('>'));
            current.fields.push(Field {
                name: name.to_owned(),
                ty: inner.unwrap_or(ty).to_owned(),
                optional: inner.is_some(),
                doc: std::mem::take(&mut doc),
            });
        } else {
            doc.clear();
            if line == "}" {
                found.extend(open.take());
            }
        }
    }
    found
}

/// Adds the section of the struct `ty` at `path`, then those nested in it.
fn collect(all: &HashMap<String, Struct>, ty: &str, path: &str, out: &mut Vec<Section>) {
    let current = &all[ty];
    let mut section = Section {
        path: path.to_owned(),
        doc: current.doc.clone(),
        keys: Vec::new(),
    };
    let mut nested = Vec::new();
    for field in &current.fields {
        let dot = if path.is_empty() { "" } else { "." };
        let path = format!("{path}{dot}{}", field.name);
        let entry = field
            .ty
            .strip_prefix("Vec<")
            .and_then(|t| t.strip_suffix('>'));
        if all.contains_key(&field.ty) {
            nested.push((field.ty.as_str(), path));
            continue;
        }
        section.keys.push(key(&path, field));
        if let Some(entry) = entry.filter(|entry| all.contains_key(*entry)) {
            nested.push((entry, format!("{path}[]")));
        }
    }
    out.push(section);
    for (ty, path) in nested {
        collect(all, ty, &path, out);
    }
}

/// Splits the comment of `field` into its description and its default.
fn key(path: &str, field: &Field) -> Key {
    let doc = field.doc.split_whitespace().collect::<Vec<_>>().join(" ");
    let (description, default) = if let Some(text) = doc.strip_suffix(" Required.") {
        (text, "required")
    } else if let Some((text, value)) = doc.rsplit_once(" Default: ") {
        (text, value.trim_end_matches('.'))
    } else {
        assert!(field.optional, "the comment of `{path}` states no default");
        (doc.as_str(), "not set")
    };
    assert!(!description.contains('|'), "`{path}`: `|` breaks the table");
    Key {
        path: path.to_owned(),
        default: default.to_owned(),
        description: description.to_owned(),
    }
}

fn sections(process: &Process) -> Vec<Section> {
    let all = process.sources.iter().flat_map(|s| structs(s)).collect();
    let mut out = Vec::new();
    collect(&all, process.root, "", &mut out);
    // `[storage]` holds nothing but `[storage.s3]`.
    out.retain(|section| !section.keys.is_empty());
    out
}

/// Every leaf key of a TOML table; keys of array entries as `users[].name`.
fn leaf_keys(table: &toml::Table, prefix: &str, out: &mut Vec<String>) {
    for (name, value) in table {
        let path = format!("{prefix}{name}");
        match value {
            toml::Value::Table(inner) => leaf_keys(inner, &format!("{path}."), out),
            toml::Value::Array(entries) => {
                for entry in entries.iter().filter_map(|entry| entry.as_table()) {
                    leaf_keys(entry, &format!("{path}[]."), out);
                }
                out.push(path);
            }
            _ => out.push(path),
        }
    }
}

#[test]
fn every_key_of_the_full_files_is_documented() {
    for process in processes() {
        let mut in_file = Vec::new();
        leaf_keys(&toml::from_str(process.full).unwrap(), "", &mut in_file);
        in_file.sort();
        let sections = sections(&process);
        for section in &sections {
            let path = &section.path;
            assert!(!section.doc.is_empty(), "`[{path}]` has no comment");
            for key in &section.keys {
                let path = &key.path;
                assert!(!key.description.is_empty(), "`{path}` is not described");
            }
        }
        let keys = sections.iter().flat_map(|section| &section.keys);
        let mut documented: Vec<_> = keys.map(|key| key.path.clone()).collect();
        documented.sort();
        assert_eq!(documented, in_file, "{}", process.name);
    }
}

/// Setting a key to its documented default changes nothing, and leaving out
/// a required key fails.
#[test]
fn the_documented_defaults_are_true() {
    for process in processes() {
        let unchanged = (process.load)(process.minimal, Vec::new()).unwrap();
        let sections = sections(&process);
        for key in sections.iter().flat_map(|section| &section.keys) {
            let path = key.path.as_str();
            // The keys of an array entry have no variable of their own.
            let Some(env_key) = process.keys.iter().find(|key| key.path == path) else {
                assert!(path.contains("[]."), "`{path}` is not in the key table");
                continue;
            };
            let in_minimal = process.minimal.contains(&format!("{path} = "));
            assert_eq!(key.default == "required", in_minimal, "`{path}`");
            if in_minimal {
                let lines = process.minimal.lines();
                let without: Vec<_> = lines.filter(|line| !line.starts_with(path)).collect();
                let result = (process.load)(&without.join("\n"), Vec::new());
                assert!(result.is_err(), "`{path}` is not required");
            } else if key.default != "not set" {
                let value = key.default.trim_matches('`').trim_matches('"').to_owned();
                let set = (process.load)(process.minimal, vec![(env_key.var_name(), value)]);
                assert_eq!(set.unwrap(), unchanged, "the default of `{path}`");
            }
        }
    }
}
