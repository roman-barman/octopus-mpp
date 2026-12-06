//! A string that never shows itself in `Debug` output.

use std::fmt;

use serde::{Deserialize, Deserializer};

/// A secret configuration value: an S3 secret key, a session token.
///
/// The value is read from the TOML file or from an `OCTOPUS_*` environment
/// variable like any other string, but `Debug` prints `"[redacted]"`, so a
/// configuration struct can be logged whole (the scheduler logs its resolved
/// configuration at start-up) without leaking it. The type deliberately
/// implements neither `Display` nor `Serialize`: the only way to the value is
/// [`SecretString::expose`], which makes every use visible in the code. It
/// has no `PartialEq` either: `==` is not constant-time, so comparing a
/// credential a client sent must use a dedicated constant-time check.
///
/// The protection is against printing only: the value is not wiped from
/// memory when dropped, which v1 does not need (a reader of the process's
/// memory has the configuration file too).
#[derive(Clone)]
pub struct SecretString(String);

impl SecretString {
    /// Wraps a value read from somewhere other than a configuration file.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the secret itself, to hand to the client that needs it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("\"[redacted]\"")
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::SecretString;

    #[test]
    fn debug_hides_the_value() {
        let secret = SecretString::new("hunter2");
        let printed = format!("{secret:?}");
        assert_eq!(printed, "\"[redacted]\"");
        assert!(!printed.contains("hunter2"));
    }

    #[test]
    fn expose_returns_the_value() {
        assert_eq!(SecretString::new("hunter2").expose(), "hunter2");
    }
}
