//! Plan codecs and session options shared by the octopus-mpp processes.
//!
//! One job: define what the scheduler and the executors must agree on over
//! the cluster port. [`OctopusOptions`] registers the `octopus.*` session
//! options, so that they survive the trip from the session to an executor.
//! The plan codecs arrive with the second half of task 2.5 of the
//! `v1-read-only-engine` change.

mod options;

pub use options::OctopusOptions;
