//! `[auth]` of the scheduler: the users and how long their sessions live.

use serde::Deserialize;

use crate::common::{invalid, non_empty, seconds};
use crate::{ConfigError, ExposeSecret, SecretString};

/// `[auth]`: who may connect (D6).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthConfig {
    /// A session not used for this long expires, and its token with it.
    /// Default: `3600`.
    pub idle_timeout_secs: u64,
    /// `[[auth.users]]`: the users; in the environment, a TOML array of
    /// inline tables in `OCTOPUS_AUTH_USERS`. Default: `[]`.
    pub users: Vec<UserConfig>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            idle_timeout_secs: 3600,
            users: Vec::new(),
        }
    }
}

/// One entry of `[[auth.users]]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserConfig {
    /// The login name, unique among the users. Required.
    pub name: String,
    /// The Argon2id hash of the password (`$argon2id$...`); a plain-text
    /// password is refused (`access-control` spec). Only the prefix is
    /// checked here; `octopus-auth` parses the whole hash when the
    /// scheduler starts. Required.
    pub password_hash: SecretString,
    /// `admin` may run DDL and use the monitoring API, `reader` may only
    /// read. Required.
    pub role: Role,
}

/// The two roles of v1 (`access-control` spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// May run DDL and use the monitoring API.
    Admin,
    /// May only read.
    Reader,
}

/// A text that names no [`Role`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("must be admin or reader, not '{0}'")]
pub struct UnknownRole(String);

/// The name of a role, as the configuration file spells it.
impl From<Role> for &'static str {
    fn from(role: Role) -> Self {
        match role {
            Role::Admin => "admin",
            Role::Reader => "reader",
        }
    }
}

/// The reverse: the role with this name.
impl TryFrom<&str> for Role {
    type Error = UnknownRole;

    fn try_from(name: &str) -> Result<Self, Self::Error> {
        match name {
            "admin" => Ok(Self::Admin),
            "reader" => Ok(Self::Reader),
            _ => Err(UnknownRole(name.to_owned())),
        }
    }
}

impl AuthConfig {
    /// An idle timeout of 1 s to 100 years; every user has a name of its
    /// own, without surrounding whitespace, and an Argon2id hash.
    pub fn validate(&self) -> Result<(), ConfigError> {
        seconds("auth.idle_timeout_secs", self.idle_timeout_secs)?;
        for (index, user) in self.users.iter().enumerate() {
            let key = |field: &str| format!("auth.users[{index}].{field}");
            non_empty(&key("name"), &user.name)?;
            if !user.password_hash.expose_secret().starts_with("$argon2id$") {
                return Err(invalid(
                    &[&key("password_hash")],
                    "must be an Argon2id hash starting with `$argon2id$`, not a password",
                ));
            }
            let earlier = &self.users[..index];
            if earlier.iter().any(|other| other.name == user.name) {
                return Err(invalid(&[&key("name")], "names a user listed twice"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
