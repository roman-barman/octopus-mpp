//! Helpers shared by the tests of the process configurations.

use crate::layering::EnvKey;

/// Asserts that `keys` lists exactly the leaf keys of the TOML `file`, in
/// any order; an array counts as a leaf, like `auth.users`. Each process
/// keeps a file that sets every key, so a key missing from its table, or
/// listed there but unknown to its struct, fails this check.
pub(crate) fn assert_keys_match(keys: &[EnvKey], file: &str) {
    let table: toml::Table = toml::from_str(file).unwrap();
    let mut in_file = Vec::new();
    leaf_keys(&table, "", &mut in_file);
    in_file.sort();
    let mut in_table: Vec<String> = keys.iter().map(|key| key.path.to_owned()).collect();
    in_table.sort();
    assert_eq!(in_file, in_table);
}

fn leaf_keys(table: &toml::Table, prefix: &str, out: &mut Vec<String>) {
    for (name, value) in table {
        let path = format!("{prefix}{name}");
        match value {
            toml::Value::Table(inner) => leaf_keys(inner, &format!("{path}."), out),
            _ => out.push(path),
        }
    }
}

/// Turns `(name, value)` pairs into an environment for `from_toml`.
pub(crate) fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(var, value)| (var.to_string(), value.to_string()))
        .collect()
}
