//! Tests of the shared sections and the validation helpers.

use super::{LogFormat, LoggingConfig, StorageConfig, invalid};

fn storage(text: &str) -> StorageConfig {
    toml::from_str(text).unwrap()
}

#[test]
fn storage_without_s3_is_valid() {
    assert!(storage("").validate().is_ok());
}

#[test]
fn s3_defaults_apply() {
    let s3 = storage("[s3]\nendpoint = \"http://minio:9000\"")
        .s3
        .unwrap();
    assert_eq!(s3.region, "us-east-1");
    assert!(!s3.path_style && !s3.allow_http);
}

#[test]
fn an_empty_endpoint_or_region_is_rejected() {
    for (text, key) in [
        ("[s3]\nendpoint = \"\"", "`storage.s3.endpoint`"),
        ("[s3]\nregion = \" \"", "`storage.s3.region`"),
    ] {
        let message = storage(text).validate().unwrap_err().to_string();
        assert!(message.contains(key), "{message}");
    }
}

#[test]
fn logging_defaults_to_text_at_info() {
    let logging: LoggingConfig = toml::from_str("").unwrap();
    assert_eq!(logging.format, LogFormat::Text);
    assert_eq!(logging.level, "info");
}

#[test]
fn an_empty_log_level_is_rejected() {
    let logging: LoggingConfig = toml::from_str("level = \"\"").unwrap();
    let message = logging.validate().unwrap_err().to_string();
    assert!(message.contains("`logging.level`"), "{message}");
}

#[test]
fn an_invalid_error_lists_every_key() {
    let one = invalid(&["a"], "bad").to_string();
    assert_eq!(one, "configuration key `a`: bad");
    let two = invalid(&["a", "b"], "bad").to_string();
    assert_eq!(two, "configuration keys `a`, `b`: bad");
}
