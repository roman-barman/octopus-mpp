//! Where the credentials of `[storage.s3]` come from (design D5).

use std::collections::HashMap;
use std::ffi::OsString;

use datafusion::common::{Result, config_datafusion_err, config_err};
use object_store::aws::{AmazonS3Builder, AmazonS3ConfigKey};
use octopus_config::{ExposeSecret, S3Config, SecretString};

/// One way to get credentials from the process environment.
struct Source {
    /// The variables that must all be set once any of them is.
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

/// The sources of the environment; the first one with any required variable
/// set is used. The order is the one in which `object_store` looks at them.
const SOURCES: [Source; 4] = [
    // Static keys.
    Source {
        required: &["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"],
        optional: &["AWS_SESSION_TOKEN"],
    },
    // Web identity.
    Source {
        required: &["AWS_WEB_IDENTITY_TOKEN_FILE", "AWS_ROLE_ARN"],
        optional: &["AWS_ROLE_SESSION_NAME"],
    },
    // Container credentials, in their two forms.
    Source {
        required: &["AWS_CONTAINER_CREDENTIALS_RELATIVE_URI"],
        optional: &[],
    },
    Source {
        required: &[
            "AWS_CONTAINER_CREDENTIALS_FULL_URI",
            "AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE",
        ],
        optional: &[],
    },
];

/// The variables whose value `object_store` puts into a header of every
/// signed request. It panics on a character that a header cannot hold.
const IN_HEADER: [&str; 2] = ["AWS_ACCESS_KEY_ID", "AWS_SESSION_TOKEN"];

/// The credential source of a process, chosen once at its start.
///
/// It holds the builder settings of that one source and of no other, so that
/// `object_store` has nothing else to fall back to. Without any setting
/// `object_store` asks the instance metadata service; [`Credentials::resolve`]
/// allows that only against AWS itself.
#[derive(Debug)]
pub(crate) struct Credentials {
    settings: Vec<(AmazonS3ConfigKey, SecretString)>,
}

impl Credentials {
    /// Chooses the source: the keys of `s3`, then the variables of `env`,
    /// then the instance metadata service. Fails when a source is incomplete
    /// or when a custom endpoint has none.
    pub(crate) fn resolve(
        s3: &S3Config,
        env: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Result<Self> {
        // The validation of `octopus-config` lets a secret or a token through
        // only next to a key id.
        if let Some(id) = &s3.access_key_id {
            let mut settings = vec![(AmazonS3ConfigKey::AccessKeyId, id.clone().into())];
            if let Some(secret) = &s3.secret_access_key {
                settings.push((AmazonS3ConfigKey::SecretAccessKey, secret.clone()));
            }
            if let Some(token) = &s3.session_token {
                settings.push((AmazonS3ConfigKey::Token, token.clone()));
            }
            return Ok(Self { settings });
        }
        let env = credential_variables(env)?;
        for source in &SOURCES {
            if source.required.iter().any(|name| env.contains_key(name)) {
                return Self::from_source(source, &env);
            }
        }
        if s3.endpoint.is_some() {
            let sets = SOURCES.map(|source| source.required.join(" and "));
            return config_err!(
                "the storage credentials are missing, and storage.s3.endpoint needs them: set \
                 storage.s3.access_key_id and storage.s3.secret_access_key, or the variables {}",
                sets.join(", or ")
            );
        }
        Ok(Self { settings: vec![] })
    }

    fn from_source(source: &Source, env: &HashMap<&'static str, String>) -> Result<Self> {
        let mut settings = Vec::new();
        for name in source.required {
            let value = env.get(name).ok_or_else(|| {
                config_datafusion_err!(
                    "the storage credentials in the environment are incomplete: {name} is not \
                     set, is empty, or is not Unicode; {} belong together",
                    source.required.join(" and ")
                )
            })?;
            settings.push((config_key(name)?, value.clone().into()));
        }
        for name in source.optional {
            if let Some(value) = env.get(name) {
                settings.push((config_key(name)?, value.clone().into()));
            }
        }
        Ok(Self { settings })
    }

    /// Hands the credentials to the builder of a store.
    pub(crate) fn apply(&self, builder: AmazonS3Builder) -> AmazonS3Builder {
        self.settings.iter().fold(builder, |builder, (key, value)| {
            builder.with_config(*key, value.expose_secret())
        })
    }
}

/// Picks the variables of [`SOURCES`] out of the environment. One that is
/// empty or not Unicode counts as not set.
fn credential_variables(
    env: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<HashMap<&'static str, String>> {
    let mut found = HashMap::new();
    for (name, value) in env {
        let known = SOURCES
            .iter()
            .flat_map(|source| source.required.iter().chain(source.optional))
            .find(|known| name == **known);
        let (Some(name), Some(value)) = (known, value.to_str()) else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        // None of the variables has a use for these; they are a slip.
        if value.trim() != value || value.contains(char::is_control) {
            return config_err!("{name} must not contain stray whitespace or control characters");
        }
        // Not for every variable: the path of a token file may hold any text.
        if IN_HEADER.contains(name) && !value.is_ascii() {
            return config_err!("{name} must contain only printable ASCII characters");
        }
        found.insert(*name, value.to_owned());
    }
    Ok(found)
}

/// The builder setting of a variable: `object_store` names its settings like
/// the variables, in lower case.
fn config_key(variable: &str) -> Result<AmazonS3ConfigKey> {
    Ok(variable.to_ascii_lowercase().parse()?)
}

#[cfg(test)]
mod tests;
