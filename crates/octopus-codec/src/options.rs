//! [`OctopusOptions`]: the `octopus.*` options of a session.

use std::any::Any;
use std::num::NonZeroU64;

use datafusion::common::config::{ConfigEntry, ConfigExtension, ExtensionOptions};
use datafusion::common::{Result, config_err};
use octopus_config::{MAX_SECS, Role};

const USER: &str = "octopus.user";
const ROLE: &str = "octopus.role";
const QUERY_TIMEOUT: &str = "octopus.query_timeout";

/// The `octopus.*` options that a session carries (design D9).
///
/// Ballista ships a session's options to the executors as key-value pairs and
/// drops, with no more than a debug log line, every pair whose namespace the
/// receiver does not know. So both processes register this type in their
/// config producer, with `SessionConfig::with_option_extension`.
///
/// The type accepts a `SET` of any of its options. `user` and `role` are
/// identity: `octopus-session` sets them and refuses a client's `SET`.
///
/// Written by hand rather than with DataFusion's `extensions_options!`: that
/// macro lists the options without their `octopus.` prefix, and the receiver
/// would drop them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OctopusOptions {
    /// `octopus.user`: the authenticated user; `None` until one is set.
    pub user: Option<String>,
    /// `octopus.role`: the role of that user; `None` grants nothing.
    pub role: Option<Role>,
    /// `octopus.query_timeout`: how many seconds a query may run; `None` is no
    /// limit. In SQL it is a whole number with a unit: `30s`, `5m`, or `2h`.
    /// Setting `0s` removes the limit, because DataFusion's `RESET` works only
    /// on its own `datafusion.*` options.
    pub query_timeout_secs: Option<NonZeroU64>,
}

impl ConfigExtension for OctopusOptions {
    const PREFIX: &'static str = "octopus";
}

impl ExtensionOptions for OctopusOptions {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn cloned(&self) -> Box<dyn ExtensionOptions> {
        Box::new(self.clone())
    }

    /// Sets one option from its text form. DataFusion has already removed the
    /// `octopus.` prefix from `key`.
    fn set(&mut self, key: &str, value: &str) -> Result<()> {
        match key {
            "user" => self.user = Some(value.to_owned()),
            "role" => self.role = Some(parse_role(value)?),
            "query_timeout" => self.query_timeout_secs = parse_timeout(value)?,
            _ => return config_err!("unknown option octopus.{key}"),
        }
        Ok(())
    }

    /// Lists the options under their full names, in the text form that
    /// [`Self::set`] reads back.
    fn entries(&self) -> Vec<ConfigEntry> {
        vec![
            ConfigEntry {
                key: USER.to_owned(),
                value: self.user.clone(),
                description: "The authenticated user of the session (read-only)",
            },
            ConfigEntry {
                key: ROLE.to_owned(),
                value: self.role.map(|role| role_name(role).to_owned()),
                description: "The role of the user, admin or reader (read-only)",
            },
            ConfigEntry {
                key: QUERY_TIMEOUT.to_owned(),
                value: self.query_timeout_secs.map(|secs| format!("{secs}s")),
                description: "How long a query may run, e.g. 30s; 0s is no limit",
            },
        ]
    }
}

/// The name of a role, as the configuration file spells it.
fn role_name(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::Reader => "reader",
    }
}

/// The reverse of [`role_name`].
fn parse_role(value: &str) -> Result<Role> {
    match value {
        "admin" => Ok(Role::Admin),
        "reader" => Ok(Role::Reader),
        _ => config_err!("{ROLE} must be admin or reader, not '{value}'"),
    }
}

/// Reads a time limit into seconds, at most [`MAX_SECS`]; zero is no limit.
fn parse_timeout(value: &str) -> Result<Option<NonZeroU64>> {
    let seconds = [("s", 1), ("m", 60), ("h", 3600)]
        .into_iter()
        .find_map(|(unit, factor)| {
            let number: u64 = value.strip_suffix(unit)?.parse().ok()?;
            number.checked_mul(factor)
        })
        .filter(|seconds| *seconds <= MAX_SECS);
    match seconds {
        Some(seconds) => Ok(NonZeroU64::new(seconds)),
        None => config_err!(
            "{QUERY_TIMEOUT} must be a whole number of s, m, or h, such as 30s, \
             and at most {MAX_SECS}s, not '{value}'"
        ),
    }
}

#[cfg(test)]
mod tests;
