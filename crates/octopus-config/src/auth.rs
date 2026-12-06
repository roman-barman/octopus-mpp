//! `[auth]` of the scheduler: the users and how long their sessions live.

use serde::Deserialize;

use crate::common::{invalid, non_empty, positive};
use crate::{ConfigError, ExposeSecret, SecretString};

/// `[auth]`: who may connect (D6).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthConfig {
    /// A session not used for this long expires, and its token with it.
    pub idle_timeout_secs: u64,
    /// `[[auth.users]]`: the users; in the environment, a TOML array of
    /// inline tables in `OCTOPUS_AUTH_USERS`.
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
    /// The login name.
    pub name: String,
    /// The Argon2id hash of the password (`$argon2id$...`); a plain-text
    /// password is refused (`access-control` spec).
    pub password_hash: SecretString,
    /// What the user may do.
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

impl AuthConfig {
    /// A positive idle timeout; every user has a name of its own and an
    /// Argon2id hash.
    pub fn validate(&self) -> Result<(), ConfigError> {
        positive("auth.idle_timeout_secs", self.idle_timeout_secs)?;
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
