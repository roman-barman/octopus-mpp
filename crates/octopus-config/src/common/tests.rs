//! Tests of the shared sections and the validation helpers.

use super::{LogFormat, LoggingConfig, SHARED_KEYS, StorageConfig, invalid};
use crate::layering::key_table_conflict;

fn storage(text: &str) -> StorageConfig {
    toml::from_str(text).unwrap()
}

#[test]
fn the_shared_keys_have_no_conflict() {
    assert_eq!(key_table_conflict(SHARED_KEYS), None);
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
fn a_filter_that_would_log_almost_nothing_is_rejected() {
    let check = |level: &str| {
        let logging = LoggingConfig {
            level: level.to_owned(),
            ..Default::default()
        };
        logging.validate().map_err(|error| error.to_string())
    };
    let bad = [
        "",
        "inof",
        "warning",
        "octopus_executor",
        "a=debug, info",
        "info,",
        "info=",
        "level=info",
        "info;a=debug",
        "a=debug",
        "info,a=",
    ];
    for level in bad {
        let message = check(level).unwrap_err();
        assert!(message.contains("`logging.level`"), "{level}: {message}");
    }
    for level in ["info", "WARN", "off,a::b=trace", "a=debug,info"] {
        check(level).unwrap();
    }
}

#[test]
fn an_invalid_error_lists_every_key() {
    let one = invalid(&["a"], "bad").to_string();
    assert_eq!(one, "configuration key `a`: bad");
    let two = invalid(&["a", "b"], "bad").to_string();
    assert_eq!(two, "configuration keys `a`, `b`: bad");
}

#[test]
fn unusable_s3_settings_name_their_keys() {
    let cases = [
        (
            r#"endpoint = "http://minio:9000""#,
            "`storage.s3.allow_http`",
        ),
        (
            r#"endpoint = "HTTP://minio:9000""#,
            "`storage.s3.allow_http`",
        ),
        (r#"endpoint = "minio:9000""#, "key `storage.s3.endpoint`"),
        (
            r#"endpoint = " https://minio""#,
            "key `storage.s3.endpoint`",
        ),
        (r#"access_key_id = "a""#, "`storage.s3.secret_access_key`"),
        (r#"secret_access_key = "s""#, "`storage.s3.access_key_id`"),
        (r#"session_token = "t""#, "`storage.s3.session_token`"),
        (
            "access_key_id = \"a\"\nsecret_access_key = \"\"",
            "key `storage.s3.secret",
        ),
    ];
    for (line, key) in cases {
        let message = storage(&format!("[s3]\n{line}"))
            .validate()
            .unwrap_err()
            .to_string();
        assert!(message.contains(key), "{line}: {message}");
    }
}

#[test]
fn a_minio_setup_is_valid() {
    let text = "[s3]\nendpoint = \"http://minio:9000\"\nallow_http = true\n\
                access_key_id = \"a\"\nsecret_access_key = \"s\"";
    assert!(storage(text).validate().is_ok());
}

#[test]
fn a_user_or_password_in_the_endpoint_is_rejected_without_echoing_it() {
    let endpoints = [
        "https://ann:hunter2@s3.local",
        "https://ann@s3.local",
        "https://:hunter2@s3.local",
        // Without a scheme, and with a slash that ends the host for a URL
        // parser: still a password that somebody typed.
        "ann:hunter2@s3.local",
        "https://ann:hunter2/x@s3.local",
    ];
    for endpoint in endpoints {
        let message = storage(&format!("[s3]\nendpoint = \"{endpoint}\""))
            .validate()
            .unwrap_err()
            .to_string();
        assert!(message.contains("key `storage.s3.endpoint`"), "{message}");
        assert!(message.contains("user or password"), "{message}");
        for part in ["ann", "hunter2", "s3.local"] {
            assert!(!message.contains(part), "{endpoint}: {message}");
        }
    }
}

#[test]
fn a_character_that_no_request_header_can_hold_is_rejected_without_the_value() {
    let keys = "access_key_id = \"a\"\nsecret_access_key = \"s\"";
    for bad in ["sk\u{e9}y", "sk\\ny", "sk\\u007fy", "sk\u{2013}y"] {
        for (key, text) in [
            ("region", format!("region = \"{bad}\"")),
            (
                "access_key_id",
                format!("access_key_id = \"{bad}\"\nsecret_access_key = \"s\""),
            ),
            (
                "session_token",
                format!("{keys}\nsession_token = \"{bad}\""),
            ),
        ] {
            let message = storage(&format!("[s3]\n{text}"))
                .validate()
                .unwrap_err()
                .to_string();
            assert!(
                message.contains(&format!("`storage.s3.{key}`")),
                "{message}"
            );
            assert!(message.contains("printable ASCII"), "{message}");
            assert!(!message.contains("sk"), "{message}");
        }
    }
}
