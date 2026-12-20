//! Object storage access for octopus-mpp.
//!
//! One job: turn the `[storage.s3]` configuration into object stores, so
//! that every reader uses the same endpoint and credentials on scheduler and
//! executors alike. [`StorageRegistry`] is the DataFusion
//! `ObjectStoreRegistry` that resolves `s3://` (any S3-compatible endpoint)
//! and `file://` locations. Creating it also chooses the credential source and
//! refuses an incomplete one, so a process creates it once, at its start.

mod credentials;
mod registry;

pub use registry::StorageRegistry;
