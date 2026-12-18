//! [`StorageRegistry`]: from a table location to the store that holds it.

use std::ffi::OsString;
use std::sync::Arc;

use datafusion::common::{DataFusionError, Result, config_err};
use datafusion::execution::object_store::{DefaultObjectStoreRegistry, ObjectStoreRegistry};
use object_store::ObjectStore;
use object_store::aws::AmazonS3Builder;
use octopus_config::{ExposeSecret, S3Config, StorageConfig};
use url::Url;

/// DataFusion's object store registry, filled from the process configuration.
///
/// DataFusion asks it for a store whenever it lists or reads a location.
/// `file://` is the local file system. An `s3://` bucket gets its store on
/// first use, because the buckets are known only from the table locations;
/// all buckets share the endpoint and credentials of `[storage.s3]`.
#[derive(Debug)]
pub struct StorageRegistry {
    s3: Option<S3Config>,
    /// The stores built so far. It starts with the one for `file://`.
    stores: DefaultObjectStoreRegistry,
}

impl StorageRegistry {
    /// Creates the registry of a process. It contacts no store: a wrong
    /// endpoint or credential shows at the first request.
    pub fn new(config: &StorageConfig) -> Self {
        Self {
            s3: config.s3.clone(),
            stores: DefaultObjectStoreRegistry::new(),
        }
    }

    fn build_s3(&self, bucket: &str) -> Result<Arc<dyn ObjectStore>> {
        let Some(s3) = &self.s3 else {
            return config_err!("an s3:// location needs the [storage.s3] configuration");
        };
        let store = s3_builder(s3, bucket, std::env::vars_os())?.build()?;
        Ok(Arc::new(store))
    }
}

impl ObjectStoreRegistry for StorageRegistry {
    fn register_store(
        &self,
        url: &Url,
        store: Arc<dyn ObjectStore>,
    ) -> Option<Arc<dyn ObjectStore>> {
        self.stores.register_store(url, store)
    }

    fn get_store(&self, url: &Url) -> Result<Arc<dyn ObjectStore>> {
        // Checked before the lookup, whose key leaves out user and password:
        // a bucket that is already known must not let them through. The error
        // does not repeat the location, since it may hold a secret.
        if url.scheme() == "s3" && !is_plain_bucket(url) {
            return config_err!(
                "an S3 location must be s3://<bucket>/<key>, without user, password, or port"
            );
        }
        if let Ok(store) = self.stores.get_store(url) {
            return Ok(store);
        }
        match (url.scheme(), url.host_str()) {
            ("s3", Some(bucket)) => {
                // Two first requests at once may both build a store; the
                // later one stays, and both work.
                let store = self.build_s3(bucket)?;
                self.stores.register_store(url, Arc::clone(&store));
                Ok(store)
            }
            (scheme, _) => config_err!(
                "unsupported {scheme}:// location: use s3://<bucket>/<key> or file:///<path>"
            ),
        }
    }
}

/// Whether the part of the URL before the path is a bucket name and nothing
/// else.
fn is_plain_bucket(url: &Url) -> bool {
    url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

/// Describes the store of one bucket. `env` is the process environment, used
/// only for credentials and only when the configuration has none.
fn s3_builder(
    s3: &S3Config,
    bucket: &str,
    env: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<AmazonS3Builder> {
    let mut builder = AmazonS3Builder::new()
        .with_bucket_name(bucket)
        .with_region(&s3.region)
        .with_allow_http(s3.allow_http)
        .with_virtual_hosted_style_request(!s3.path_style);
    if let Some(endpoint) = &s3.endpoint {
        builder = builder.with_endpoint(if s3.path_style {
            endpoint.clone()
        } else {
            bucket_endpoint(endpoint, bucket)?
        });
    }
    // Validation lets a secret or a token through only next to a key id.
    if let Some(id) = &s3.access_key_id {
        builder = builder.with_access_key_id(id);
        if let Some(secret) = &s3.secret_access_key {
            builder = builder.with_secret_access_key(secret.expose_secret());
        }
        if let Some(token) = &s3.session_token {
            builder = builder.with_token(token.expose_secret());
        }
        return Ok(builder);
    }
    // Not `AmazonS3Builder::from_env`: it would also take the endpoint and
    // other settings from variables that our configuration does not mention.
    // A variable that is not Unicode or is set but empty counts as not set.
    for (name, value) in env {
        let (Some(name), Some(value)) = (name.to_str(), value.to_str()) else {
            continue;
        };
        if value.is_empty() || !CREDENTIAL_VARIABLES.contains(&name) {
            continue;
        }
        // `object_store` panics on a key id or token that no header can hold.
        if value.trim() != value || value.contains(char::is_control) {
            return config_err!("{name} must not contain stray whitespace or control characters");
        }
        builder = builder.with_config(name.to_ascii_lowercase().parse()?, value);
    }
    Ok(builder)
}

/// Puts the bucket in front of the endpoint's host, as `bucket.endpoint`.
/// `object_store` does not do it: in this style it expects an endpoint that
/// already names the bucket.
fn bucket_endpoint(endpoint: &str, bucket: &str) -> Result<String> {
    let with_bucket = || {
        let mut url = Url::parse(endpoint).ok()?;
        let host = format!("{bucket}.{}", url.domain()?);
        url.set_host(Some(&host)).ok()?;
        Some(url.as_str().trim_end_matches('/').to_owned())
    };
    with_bucket().ok_or_else(|| {
        DataFusionError::Configuration(format!(
            "storage.s3.endpoint cannot be combined with the bucket {bucket} as a host name; \
             set storage.s3.path_style = true"
        ))
    })
}

/// The variables that say who we are, rather than where requests go.
const CREDENTIAL_VARIABLES: [&str; 9] = [
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_WEB_IDENTITY_TOKEN_FILE",
    "AWS_ROLE_ARN",
    "AWS_ROLE_SESSION_NAME",
    "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
    "AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE",
];

#[cfg(test)]
mod tests;
