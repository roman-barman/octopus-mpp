//! The log output of the process, from `[logging]`.

use octopus_config::{LogFormat, LoggingConfig};
use tracing_subscriber::EnvFilter;

/// Why there is no log output. The executor does not start then.
#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    /// `logging.level` is not a filter.
    #[error("configuration key `logging.level`: {0}")]
    Level(tracing_subscriber::filter::ParseError),
    /// Something in this process already receives the log events.
    #[error("cannot start logging: {0}")]
    Init(Box<dyn std::error::Error + Send + Sync>),
}

/// Sends the log events of this process, Ballista's included, to standard
/// output. Call it once.
pub fn init(config: &LoggingConfig) -> Result<(), LoggingError> {
    let filter = EnvFilter::try_new(&config.level).map_err(LoggingError::Level)?;
    let output = tracing_subscriber::fmt().with_env_filter(filter);
    match config.format {
        LogFormat::Json => output.json().try_init(),
        LogFormat::Text => output.with_ansi(false).try_init(),
    }
    .map_err(LoggingError::Init)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_filter_names_the_key() {
        let config = LoggingConfig {
            level: "a=b=c".to_owned(),
            ..Default::default()
        };
        let error = init(&config).unwrap_err().to_string();
        assert!(error.contains("`logging.level`"), "{error}");
    }
}
