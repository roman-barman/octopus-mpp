//! Plan codecs and session options shared by the octopus-mpp processes.
//!
//! One job: define what the scheduler and the executors must agree on over
//! the cluster port.
//!
//! - [`OctopusLogicalCodec`] and [`OctopusPhysicalCodec`] let plan nodes
//!   travel between processes. Today they pass everything to Ballista's
//!   default codecs; the Delta Lake branch arrives with task 9.2 of the
//!   `v1-read-only-engine` change.
//! - [`OctopusOptions`] registers the `octopus.*` session options, so that
//!   they survive the trip from the session to an executor.

mod logical;
mod options;
mod physical;
#[cfg(test)]
mod test_support;

pub use logical::OctopusLogicalCodec;
pub use options::OctopusOptions;
pub use physical::OctopusPhysicalCodec;
