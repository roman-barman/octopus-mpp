use std::sync::Mutex;

use async_trait::async_trait;
use futures::TryStreamExt;
use object_store::aws::AmazonS3ConfigKey;
use object_store::client::{
    HttpClient, HttpConnector, HttpError, HttpRequest, HttpResponse, HttpService,
};
use object_store::path::Path;
use object_store::{ClientConfigKey, ClientOptions, ObjectStoreExt};

use super::*;

const SECRET: &str = "very-secret-key";

fn s3_config(endpoint: &str) -> S3Config {
    S3Config {
        endpoint: Some(endpoint.to_owned()),
        region: "us-east-1".to_owned(),
        access_key_id: Some("key-id".to_owned()),
        secret_access_key: Some(SECRET.to_owned().into()),
        session_token: Some("session-token".to_owned().into()),
        path_style: true,
        allow_http: true,
    }
}

fn registry(s3: Option<S3Config>) -> StorageRegistry {
    StorageRegistry::with_env(&StorageConfig { s3 }, []).unwrap()
}

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

fn error(registry: &StorageRegistry, location: &str) -> String {
    registry.get_store(&url(location)).unwrap_err().to_string()
}

/// The value the builder for bucket `data` ends up with for `key`.
fn built(s3: &S3Config, env: &[(&str, &str)], key: AmazonS3ConfigKey) -> Option<String> {
    let env = env.iter().map(|(k, v)| (k.into(), v.into()));
    let credentials = Credentials::resolve(s3, env).unwrap();
    let builder = s3_builder(s3, &credentials, "data").unwrap();
    builder.get_config_value(&key)
}

/// Stands in for the network: keeps every request and answers with a listing
/// of one object, `t/a.parquet`.
#[derive(Debug, Clone, Default)]
struct OneListing(Arc<Mutex<Vec<HttpRequest>>>);

impl HttpConnector for OneListing {
    fn connect(&self, _: &ClientOptions) -> object_store::Result<HttpClient> {
        Ok(HttpClient::new(self.clone()))
    }
}

#[async_trait]
impl HttpService for OneListing {
    async fn call(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        self.0.lock().unwrap().push(request);
        let body = "<ListBucketResult><Contents><Key>t/a.parquet</Key>\
                    <LastModified>2026-01-01T00:00:00Z</LastModified>\
                    <Size>7</Size></Contents></ListBucketResult>";
        Ok(HttpResponse::new(body.to_owned().into()))
    }
}

#[tokio::test]
async fn reads_a_local_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("t.txt");
    std::fs::write(&file, "content").unwrap();
    let location = Url::from_file_path(&file).unwrap();

    let store = registry(None).get_store(&location).unwrap();

    let path = Path::from_url_path(location.path()).unwrap();
    let bytes = store.get(&path).await.unwrap().bytes().await.unwrap();
    assert_eq!(&bytes[..], b"content");
}

#[tokio::test]
async fn lists_a_bucket_with_path_style_and_the_configured_credentials() {
    let network = OneListing::default();
    let s3 = s3_config("http://minio:9000");
    let credentials = Credentials::resolve(&s3, []).unwrap();
    let store = s3_builder(&s3, &credentials, "data")
        .unwrap()
        .with_http_connector(network.clone())
        .build()
        .unwrap();

    let objects: Vec<_> = store.list(None).try_collect().await.unwrap();

    assert_eq!(objects[0].location, Path::from("t/a.parquet"));
    let requests = network.0.lock().unwrap();
    let request = &requests[0];
    let uri = request.uri().to_string();
    assert!(uri.starts_with("http://minio:9000/data?"), "{uri}");
    let header = |name: &str| request.headers()[name].to_str().unwrap();
    assert!(header("authorization").contains("Credential=key-id/"));
    assert_eq!(header("x-amz-security-token"), "session-token");
    assert!(!format!("{request:?}").contains(SECRET));
}

#[test]
fn one_bucket_is_built_once_and_buckets_do_not_share_a_store() {
    let registry = registry(Some(s3_config("http://minio:9000")));
    let first = registry.get_store(&url("s3://data/a")).unwrap();
    let again = registry.get_store(&url("s3://data/b")).unwrap();
    let other = registry.get_store(&url("s3://other/a")).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert!(!Arc::ptr_eq(&first, &other));
}

#[test]
fn s3_location_without_s3_configuration_names_the_missing_section() {
    let message = error(&registry(None), "s3://data/t/");
    assert!(message.contains("storage.s3"), "{message}");
}

#[test]
fn unsupported_location_names_the_supported_ones() {
    let registry = registry(Some(s3_config("http://minio:9000")));
    for location in ["gs://data/t/", "file://host/t/"] {
        let message = error(&registry, location);
        assert!(message.contains("s3://"), "{message}");
        assert!(message.contains("file:///"), "{message}");
    }
}

#[test]
fn location_with_credentials_or_port_is_rejected_without_echoing_it() {
    let registry = registry(Some(s3_config("http://minio:9000")));
    // A store that is already built must not let the location through.
    registry.get_store(&url("s3://data/t/")).unwrap();
    for location in [
        "s3://user:hunter2@data/t/",
        "s3://hunter2@data/t/",
        "s3://data:9000/t/",
        "s3:///t/",
    ] {
        let message = error(&registry, location);
        assert!(message.contains("s3://<bucket>/"), "{message}");
        assert!(!message.contains("hunter2"), "{message}");
    }
}

#[test]
fn without_path_style_the_bucket_becomes_part_of_the_host() {
    let mut s3 = s3_config("https://s3.example.com:8443/");
    s3.path_style = false;
    let endpoint = built(&s3, &[], AmazonS3ConfigKey::Endpoint);
    assert_eq!(
        endpoint.as_deref(),
        Some("https://data.s3.example.com:8443")
    );
}

#[test]
fn an_ip_endpoint_without_path_style_names_the_setting() {
    let mut s3 = s3_config("http://127.0.0.1:9000");
    s3.path_style = false;
    let message = error(&registry(Some(s3)), "s3://data/t/");
    assert!(message.contains("storage.s3.path_style"), "{message}");
}

#[test]
fn credentials_are_checked_when_the_registry_is_created() {
    let keyless = S3Config {
        access_key_id: None,
        secret_access_key: None,
        session_token: None,
        ..s3_config("http://minio:9000")
    };
    let config = StorageConfig { s3: Some(keyless) };
    let env = [("AWS_ACCESS_KEY_ID".into(), "env-id".into())];
    let message = StorageRegistry::with_env(&config, env).unwrap_err();
    let message = message.to_string();
    assert!(
        message.contains("AWS_SECRET_ACCESS_KEY is not set"),
        "{message}"
    );
}

#[test]
fn without_s3_configuration_the_environment_is_not_looked_at() {
    let env = [("AWS_ACCESS_KEY_ID".into(), " incomplete".into())];
    assert!(StorageRegistry::with_env(&StorageConfig { s3: None }, env).is_ok());
}

#[test]
fn plain_http_is_allowed_only_by_the_setting() {
    let mut s3 = s3_config("http://minio:9000");
    let key = AmazonS3ConfigKey::Client(ClientConfigKey::AllowHttp);
    assert_eq!(built(&s3, &[], key).as_deref(), Some("true"));
    s3.allow_http = false;
    assert_eq!(built(&s3, &[], key).as_deref(), Some("false"));
}

#[test]
fn environment_supplies_the_keys_but_not_where_requests_go() {
    let env = [
        ("AWS_ACCESS_KEY_ID", "env-id"),
        ("AWS_SECRET_ACCESS_KEY", "env-secret"),
        ("AWS_ENDPOINT_URL", "http://evil"),
        ("AWS_ENDPOINT_URL_S3", "http://evil"),
        ("AWS_REGION", "evil-1"),
    ];
    for endpoint in [Some("http://minio:9000".to_owned()), None] {
        let s3 = S3Config {
            endpoint: endpoint.clone(),
            access_key_id: None,
            secret_access_key: None,
            session_token: None,
            ..s3_config("")
        };
        let id = built(&s3, &env, AmazonS3ConfigKey::AccessKeyId);
        assert_eq!(id.as_deref(), Some("env-id"));
        assert_eq!(built(&s3, &env, AmazonS3ConfigKey::Endpoint), endpoint);
        assert_eq!(built(&s3, &env, AmazonS3ConfigKey::S3Endpoint), None);
        let region = built(&s3, &env, AmazonS3ConfigKey::Region);
        assert_eq!(region.as_deref(), Some("us-east-1"));
    }
}

#[test]
fn debug_output_shows_no_secret() {
    let registry = registry(Some(s3_config("http://minio:9000")));
    registry.get_store(&url("s3://data/t/")).unwrap();
    let debug = format!("{registry:?}");
    assert!(debug.contains("minio"), "{debug}");
    assert!(!debug.contains(SECRET), "{debug}");
    assert!(!debug.contains("session-token"), "{debug}");
}
