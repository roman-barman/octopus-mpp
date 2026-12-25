//! Tests of the `[auth]` section on its own.

use std::collections::BTreeMap;

use super::{AuthConfig, Role};
use crate::ExposeSecret;

const HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA";

fn auth(text: &str) -> AuthConfig {
    toml::from_str(text).unwrap()
}

fn user(name: &str, hash: &str) -> String {
    format!(r#"{{ name = "{name}", password_hash = "{hash}", role = "reader" }}"#)
}

fn error(text: &str) -> String {
    auth(text).validate().unwrap_err().to_string()
}

#[test]
fn users_are_read_with_their_role() {
    let config = auth(&format!("users = [{}]", user("ann", HASH)));
    assert_eq!(config.idle_timeout_secs, 3600);
    assert_eq!(config.users[0].role, Role::Reader);
    assert_eq!(config.users[0].password_hash.expose_secret(), HASH);
    assert!(config.validate().is_ok());
}

#[test]
fn a_plain_text_password_is_rejected_without_echo() {
    let message = error(&format!("users = [{}]", user("ann", "hunter2")));
    assert!(
        message.contains("`auth.users[0].password_hash`"),
        "{message}"
    );
    assert!(!message.contains("hunter2"), "{message}");
}

#[test]
fn a_user_listed_twice_is_rejected() {
    let message = error(&format!(
        "users = [{}, {}]",
        user("ann", HASH),
        user("ann", HASH)
    ));
    assert!(message.contains("`auth.users[1].name`"), "{message}");
}

#[test]
fn an_empty_name_is_rejected() {
    let message = error(&format!("users = [{}]", user("", HASH)));
    assert!(message.contains("`auth.users[0].name`"), "{message}");
}

#[test]
fn a_zero_idle_timeout_is_rejected() {
    let message = error("idle_timeout_secs = 0");
    assert!(message.contains("`auth.idle_timeout_secs`"), "{message}");
}

#[test]
fn the_password_hash_is_redacted_in_debug() {
    let printed = format!("{:?}", auth(&format!("users = [{}]", user("ann", HASH))));
    assert!(!printed.contains("argon2id"), "{printed}");
}

#[test]
fn a_name_with_surrounding_whitespace_is_rejected() {
    let message = error(&format!("users = [{}]", user("ann ", HASH)));
    assert!(message.contains("`auth.users[0].name`"), "{message}");
}

#[test]
fn an_endless_idle_timeout_is_rejected() {
    let message = error(&format!("idle_timeout_secs = {}", u64::MAX));
    assert!(message.contains("`auth.idle_timeout_secs`"), "{message}");
}

/// The names exist twice, here and in what `serde` derives for the file.
#[test]
fn a_role_has_the_same_name_in_text_and_in_the_configuration() {
    for role in [Role::Admin, Role::Reader] {
        let name: &str = role.into();
        assert_eq!(Role::try_from(name), Ok(role));
        let file: BTreeMap<String, Role> = toml::from_str(&format!("role = '{name}'")).unwrap();
        assert_eq!(file["role"], role);
    }
    let error = Role::try_from("Admin").unwrap_err().to_string();
    assert_eq!(error, "must be admin or reader, not 'Admin'");
}
