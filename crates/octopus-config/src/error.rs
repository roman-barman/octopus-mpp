//! The one error type of the crate.

/// Why a configuration could not be loaded.
///
/// Every variant names what the operator has to fix: the key (as a dotted
/// path such as `storage.s3.endpoint`), the environment variable, or the
/// line of the file. A process prints this error and exits non-zero before it
/// binds any port.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The configuration file could not be read.
    #[error("cannot read configuration file {path}: {cause}")]
    Read {
        /// The path that was given on the command line.
        path: String,
        /// The underlying I/O error. Not named `source`, so that it is not
        /// also reported as the error's source and printed twice.
        cause: std::io::Error,
    },

    /// The file is not valid TOML. Only the position and the parser's
    /// message are kept, never the offending line: it may hold a secret.
    #[error("configuration file is not valid TOML at line {line}, column {column}: {message}")]
    Syntax {
        /// The 1-based line of the error.
        line: usize,
        /// The 1-based column of the error, counted in characters.
        column: usize,
        /// What the parser expected.
        message: String,
    },

    /// A process's key table has a conflict: a bug in this crate, refused
    /// so that an override can never land on the wrong key.
    #[error("configuration key table is inconsistent: {conflict}")]
    KeyTable {
        /// The two keys and how they conflict.
        conflict: String,
    },

    /// An `OCTOPUS_*` variable's name or value is not valid Unicode.
    #[error("environment variable {var} is not valid Unicode")]
    EnvNotUnicode {
        /// The variable name, with invalid bytes replaced.
        var: String,
    },

    /// An `OCTOPUS_*` variable does not correspond to any configuration key,
    /// most likely a typo; ignoring it would silently keep the file value.
    #[error("environment variable {var} does not match any configuration key")]
    UnknownEnvVar {
        /// The variable name.
        var: String,
    },

    /// An `OCTOPUS_*` variable holds a value that is not a TOML value.
    #[error(
        "environment variable {var} (key `{key}`) is not a valid TOML value (quote a string): {message}"
    )]
    EnvValue {
        /// The variable name.
        var: String,
        /// The configuration key it overrides.
        key: String,
        /// What is wrong with it.
        message: String,
    },

    /// The keys are well-formed but their values are not acceptable, alone
    /// (an empty region) or together (a timeout not below a retention).
    #[error("configuration {}: {message}", key_list(keys))]
    Invalid {
        /// The dotted paths of every key involved.
        keys: Vec<String>,
        /// What is wrong and what is expected.
        message: String,
    },

    /// A key is unknown, missing, or has the wrong type.
    #[error("configuration key `{key}`: {message}")]
    Key {
        /// The dotted path of the key, or of the table holding an unknown key.
        key: String,
        /// What is wrong with it.
        message: String,
    },
}

/// Formats the keys of [`ConfigError::Invalid`]: "key `a`" or "keys `a`, `b`".
fn key_list(keys: &[String]) -> String {
    let quoted: Vec<String> = keys.iter().map(|key| format!("`{key}`")).collect();
    let noun = if keys.len() == 1 { "key" } else { "keys" };
    format!("{noun} {}", quoted.join(", "))
}
