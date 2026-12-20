//! [`StorageRegistry`]: from a table location to the store that holds it.

use std::ffi::OsString;
use std::sync::Arc;

use datafusion::common::{DataFusionError, Result, config_err};
use datafusion::execution::object_store::{DefaultObjectStoreRegistry, ObjectStoreRegistry};
use object_store::ObjectStore;
use object_store::aws::AmazonS3Builder;
use octopus_config::{S3Config, StorageConfig};
use url::Url;

use crate::credentials::Credentials;

/// DataFusion's object store registry, filled from the process configuration.
///
/// DataFusion asks it for a store whenever it lists or reads a location.
/// `file://` is the local file system. An `s3://` bucket gets its store on
/// first use, because the buckets are known only from the table locations;
/// all buckets share the endpoint and credentials of `[storage.s3]`.
#[derive(Debug)]
pub struct StorageRegistry {
    /// `[storage.s3]` and the credential source chosen for it.
    s3: Option<(S3Config, Credentials)>,
    /// The stores built so far. It starts with the one for `file://`.
    stores: DefaultObjectStoreRegistry,
}

impl StorageRegistry {
    /// Creates the registry of a process and chooses its credential source
    /// from the configuration and the `AWS_*` variables (design D5). A
    /// process calls this once, before it opens a port, so that missing or
    /// incomplete credentials stop the process and not a query. It contacts
    /// no store: a wrong endpoint or credential shows at the first request.
    pub fn new(config: &StorageConfig) -> Result<Self> {
        Self::with_env(config, std::env::vars_os())
    }

    /// [`Self::new`] with the process environment as a parameter.
    fn with_env(
        config: &StorageConfig,
        env: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Result<Self> {
        let s3 = match &config.s3 {
            Some(s3) => Some((s3.clone(), Credentials::resolve(s3, env)?)),
            None => None,
        };
        Ok(Self {
            s3,
            stores: DefaultObjectStoreRegistry::new(),
        })
    }

    fn build_s3(&self, bucket: &str) -> Result<Arc<dyn ObjectStore>> {
        let Some((s3, credentials)) = &self.s3 else {
            return config_err!("an s3:// location needs the [storage.s3] configuration");
        };
        let store = s3_builder(s3, credentials, bucket)?.build()?;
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

/// Describes the store of one bucket.
fn s3_builder(s3: &S3Config, credentials: &Credentials, bucket: &str) -> Result<AmazonS3Builder> {
    // Not `AmazonS3Builder::from_env`: it would also take the endpoint and
    // other settings from variables that our configuration does not mention.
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
    Ok(credentials.apply(builder))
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

#[cfg(test)]
mod tests;
