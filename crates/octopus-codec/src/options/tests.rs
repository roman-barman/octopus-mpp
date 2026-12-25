use ballista_core::extension::SessionConfigHelperExt;
use datafusion::prelude::{SessionConfig, SessionContext};

use super::*;

/// What a config producer of ours returns: the options are registered.
fn registered(options: OctopusOptions) -> SessionConfig {
    SessionConfig::new().with_option_extension(options)
}

fn options_of(config: &SessionConfig) -> OctopusOptions {
    let extensions = &config.options().extensions;
    extensions.get::<OctopusOptions>().unwrap().clone()
}

fn set(key: &str, value: &str) -> Result<OctopusOptions> {
    let mut config = registered(OctopusOptions::default());
    config.options_mut().set(key, value)?;
    Ok(options_of(&config))
}

#[test]
fn options_survive_the_trip_to_an_executor() {
    for role in [Role::Admin, Role::Reader] {
        let sent = OctopusOptions {
            user: Some("alice".to_owned()),
            role: Some(role),
            query_timeout_secs: NonZeroU64::new(90),
        };
        // The two calls Ballista itself makes on either side.
        let pairs = registered(sent.clone()).to_key_value_pairs();
        let received = registered(OctopusOptions::default()).update_from_key_value_pair(&pairs);
        assert_eq!(options_of(&received), sent);
    }
}

#[test]
fn unset_options_stay_unset_on_an_executor() {
    let pairs = registered(OctopusOptions::default()).to_key_value_pairs();
    let received = registered(OctopusOptions::default()).update_from_key_value_pair(&pairs);
    assert_eq!(options_of(&received), OctopusOptions::default());
}

#[tokio::test]
async fn sql_sets_and_removes_the_query_timeout() {
    let ctx = SessionContext::new_with_config(registered(OctopusOptions::default()));
    for (value, seconds) in [("30s", 30), ("5m", 300), ("2h", 7200), ("0s", 0)] {
        let statement = format!("SET octopus.query_timeout = '{value}'");
        ctx.sql(&statement).await.unwrap();
        let options = options_of(&ctx.copied_config());
        // `NonZeroU64::new(0)` is `None`: no limit.
        assert_eq!(options.query_timeout_secs, NonZeroU64::new(seconds));
    }
}

#[test]
fn the_query_timeout_has_the_limit_of_the_configuration() {
    let timeout = |seconds: u64| set("octopus.query_timeout", &format!("{seconds}s"));
    let longest = timeout(MAX_SECS).unwrap();
    assert_eq!(longest.query_timeout_secs, NonZeroU64::new(MAX_SECS));
    assert!(timeout(MAX_SECS + 1).is_err());
}

#[test]
fn a_wrong_value_or_name_is_refused_by_its_full_name() {
    for (key, value) in [
        ("octopus.role", "root"),
        ("octopus.role", ""),
        ("octopus.query_timeout", "30"),
        ("octopus.query_timeout", "soon"),
        ("octopus.query_timeout", "-1s"),
        ("octopus.query_timeout", "1.5h"),
        ("octopus.query_timeout", "9999999999999999999h"),
        ("octopus.query_timeout", "18446744073709551615h"),
        ("octopus.colour", "red"),
    ] {
        let error = set(key, value).unwrap_err().to_string();
        assert!(error.contains(key), "{key} = {value}: {error}");
    }
}
