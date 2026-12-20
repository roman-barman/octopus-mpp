//! Tests of the crate's public API against a running S3 server. They are
//! ignored by default, because `cargo test --workspace` must pass without one.

use std::time::{SystemTime, UNIX_EPOCH};

use datafusion::execution::object_store::ObjectStoreRegistry;
use futures::TryStreamExt;
use object_store::path::Path;
use object_store::{ObjectStoreExt, PutPayload};
use octopus_config::{S3Config, StorageConfig};
use octopus_storage::StorageRegistry;
use url::Url;

/// Needs a running S3-compatible server with an existing bucket
/// `octopus-test`. `OCTOPUS_TEST_S3_ENDPOINT` names it (default
/// `http://localhost:8333`, the S3 port of SeaweedFS), and
/// `OCTOPUS_TEST_S3_KEY` is both its key id and its secret (default
/// `octopus-test`).
#[tokio::test]
#[ignore = "needs a running S3 server"]
async fn lists_a_bucket_of_a_running_server() {
    let setting = |name, default: &str| std::env::var(name).unwrap_or(default.to_owned());
    let endpoint = setting("OCTOPUS_TEST_S3_ENDPOINT", "http://localhost:8333");
    let key = setting("OCTOPUS_TEST_S3_KEY", "octopus-test");
    let s3 = S3Config {
        endpoint: Some(endpoint),
        region: "us-east-1".to_owned(),
        access_key_id: Some(key.clone()),
        secret_access_key: Some(key.into()),
        session_token: None,
        path_style: true,
        allow_http: true,
    };
    let store = StorageRegistry::new(&StorageConfig { s3: Some(s3) })
        .unwrap()
        .get_store(&Url::parse("s3://octopus-test/").unwrap())
        .unwrap();
    // A prefix no other run uses, so that neither a parallel run nor the
    // leftovers of a failed one change what this run lists.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let prefix = format!("storage-test/{}-{}", now.as_nanos(), std::process::id());
    let path = Path::from(format!("{prefix}/listed.txt"));
    let payload = PutPayload::from_static(b"content");
    store.put(&path, payload).await.unwrap();

    let prefix = Path::from(prefix);
    let listed = store.list(Some(&prefix)).try_collect::<Vec<_>>().await;
    // Deleted before the checks, so that a failed check leaves nothing behind.
    store.delete(&path).await.unwrap();

    let objects = listed.unwrap();
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].location, path);
    assert_eq!(objects[0].size, 7);
}
