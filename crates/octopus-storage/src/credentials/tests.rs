use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use super::*;

const STATIC: [(&str, &str); 2] = [
    ("AWS_ACCESS_KEY_ID", "env-id"),
    ("AWS_SECRET_ACCESS_KEY", "env-secret"),
];
const WEB_IDENTITY: [(&str, &str); 2] = [
    ("AWS_WEB_IDENTITY_TOKEN_FILE", "/token"),
    ("AWS_ROLE_ARN", "arn:role"),
];
const CONTAINER_RELATIVE: [(&str, &str); 1] = [("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI", "/id")];
const CONTAINER_FULL: [(&str, &str); 2] = [
    ("AWS_CONTAINER_CREDENTIALS_FULL_URI", "http://pod/id"),
    ("AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE", "/pod-token"),
];

/// A `[storage.s3]` without keys, against a custom endpoint or AWS itself.
fn s3(endpoint: Option<&str>) -> S3Config {
    S3Config {
        endpoint: endpoint.map(str::to_owned),
        region: "us-east-1".to_owned(),
        access_key_id: None,
        secret_access_key: None,
        session_token: None,
        path_style: true,
        allow_http: true,
    }
}

const ENDPOINT: Option<&str> = Some("http://seaweedfs:8333");

fn os_env(env: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    env.iter().map(|(k, v)| (k.into(), v.into())).collect()
}

/// The settings of the chosen source as `(setting, value)`.
fn resolved(s3: &S3Config, env: &[(&str, &str)]) -> Vec<(String, String)> {
    let credentials = Credentials::resolve(s3, os_env(env)).unwrap();
    let plain = |(key, value): &(AmazonS3ConfigKey, SecretString)| {
        (key.as_ref().to_owned(), value.expose_secret().to_owned())
    };
    credentials.settings.iter().map(plain).collect()
}

fn refused(s3: &S3Config, env: Vec<(OsString, OsString)>) -> String {
    Credentials::resolve(s3, env).unwrap_err().to_string()
}

/// What [`resolved`] gives for exactly these variables.
fn settings(env: &[(&str, &str)]) -> Vec<(String, String)> {
    let lower = |(k, v): &(&str, &str)| (k.to_ascii_lowercase(), (*v).to_owned());
    env.iter().map(lower).collect()
}

#[test]
fn each_source_is_used_with_and_without_a_custom_endpoint() {
    let sources = [
        &STATIC[..],
        &WEB_IDENTITY,
        &CONTAINER_RELATIVE,
        &CONTAINER_FULL,
    ];
    for source in sources {
        for endpoint in [ENDPOINT, None] {
            assert_eq!(resolved(&s3(endpoint), source), settings(source));
        }
    }
}

#[test]
fn optional_variables_go_with_their_source_only() {
    let token = ("AWS_SESSION_TOKEN", "env-token");
    let session = ("AWS_ROLE_SESSION_NAME", "octopus");
    let keys = [STATIC[0], STATIC[1], token];
    assert_eq!(resolved(&s3(None), &keys), settings(&keys));
    let role = [WEB_IDENTITY[0], WEB_IDENTITY[1], session];
    assert_eq!(resolved(&s3(None), &role), settings(&role));
    // Alone they are no source.
    assert!(resolved(&s3(None), &[token, session]).is_empty());
}

#[test]
fn only_the_first_source_in_the_order_is_used() {
    let sources = [
        &STATIC[..],
        &WEB_IDENTITY,
        &CONTAINER_RELATIVE,
        &CONTAINER_FULL,
    ];
    for first in 0..sources.len() {
        let env = sources[first..].concat();
        assert_eq!(resolved(&s3(None), &env), settings(sources[first]));
    }
}

#[test]
fn an_incomplete_source_names_the_missing_variable() {
    for source in [STATIC, WEB_IDENTITY, CONTAINER_FULL] {
        for (set, missing) in [(0, 1), (1, 0)] {
            let name = source[missing].0;
            let not_unicode = OsStr::from_bytes(b"\xff").to_owned();
            let complete_later = CONTAINER_RELATIVE[0];
            let mut envs = vec![
                os_env(&[source[set]]),
                os_env(&[source[set], (name, "")]),
                [os_env(&[source[set]]), vec![(name.into(), not_unicode)]].concat(),
            ];
            // No later source is tried instead.
            if source != CONTAINER_FULL {
                envs.push(os_env(&[source[set], complete_later]));
            }
            for env in envs {
                for endpoint in [ENDPOINT, None] {
                    let message = refused(&s3(endpoint), env.clone());
                    assert!(message.contains(&format!("{name} is not set")), "{message}");
                    assert!(!message.contains(source[set].1), "{message}");
                }
            }
        }
    }
}

#[test]
fn a_custom_endpoint_without_credentials_is_refused() {
    let not_unicode = OsStr::from_bytes(b"\xff").to_owned();
    let envs = [
        vec![],
        os_env(&[("AWS_ACCESS_KEY_ID", ""), ("AWS_SECRET_ACCESS_KEY", "")]),
        os_env(&[("AWS_SESSION_TOKEN", "env-token")]),
        vec![("AWS_ACCESS_KEY_ID".into(), not_unicode)],
    ];
    for env in envs {
        let message = refused(&s3(ENDPOINT), env);
        assert!(message.contains("credentials are missing"), "{message}");
        for name in [
            "storage.s3.access_key_id",
            "storage.s3.secret_access_key",
            "AWS_ACCESS_KEY_ID",
            "AWS_WEB_IDENTITY_TOKEN_FILE",
            "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
            "AWS_CONTAINER_CREDENTIALS_FULL_URI",
        ] {
            assert!(message.contains(name), "{message}");
        }
    }
}

#[test]
fn aws_without_credentials_is_left_to_the_instance_metadata_service() {
    assert!(resolved(&s3(None), &[]).is_empty());
}

#[test]
fn stray_whitespace_or_a_control_character_is_refused_without_the_value() {
    for value in ["env-secret\n", " env-secret", "env-\tsecret", " "] {
        let env = os_env(&[STATIC[0], ("AWS_SECRET_ACCESS_KEY", value)]);
        let message = refused(&s3(None), env);
        assert!(message.contains("AWS_SECRET_ACCESS_KEY must"), "{message}");
        assert!(!message.contains("env-"), "{message}");
    }
}

#[test]
fn the_configured_keys_win_and_the_environment_is_not_looked_at() {
    let mut s3 = s3(ENDPOINT);
    s3.access_key_id = Some("key-id".to_owned());
    s3.secret_access_key = Some("secret".to_owned().into());
    let expected = settings(&[
        ("AWS_ACCESS_KEY_ID", "key-id"),
        ("AWS_SECRET_ACCESS_KEY", "secret"),
    ]);
    // Not even a stray session token or a broken value.
    let env = [("AWS_SESSION_TOKEN", "env-token"), ("AWS_ROLE_ARN", " ")];
    assert_eq!(resolved(&s3, &env), expected);
}

#[test]
fn debug_output_shows_no_credential() {
    let credentials = Credentials::resolve(&s3(None), os_env(&STATIC)).unwrap();
    let debug = format!("{credentials:?}");
    assert!(!debug.contains("env-"), "{debug}");
}

#[test]
fn a_non_ascii_key_id_or_session_token_is_refused_without_the_value() {
    for name in ["AWS_ACCESS_KEY_ID", "AWS_SESSION_TOKEN"] {
        let mut env = os_env(&STATIC);
        env.retain(|(known, _)| known != name);
        env.push((name.into(), "env-k\u{e9}y".into()));
        let message = refused(&s3(None), env);
        assert!(message.contains(name), "{message}");
        assert!(message.contains("printable ASCII"), "{message}");
        assert!(!message.contains("env-"), "{message}");
    }
}

#[test]
fn a_non_ascii_token_file_path_is_accepted() {
    let env = [
        ("AWS_WEB_IDENTITY_TOKEN_FILE", "/cl\u{e9}"),
        WEB_IDENTITY[1],
    ];
    assert_eq!(resolved(&s3(None), &env), settings(&env));
}
