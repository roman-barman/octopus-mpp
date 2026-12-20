//! Object storage access for octopus-mpp.
//!
//! One job: turn the `[storage.s3]` configuration into the forms the engine
//! needs, so that every reader uses the same endpoint and credentials on
//! scheduler and executors alike. [`StorageRegistry`] is the DataFusion
//! `ObjectStoreRegistry` that resolves `s3://` (MinIO or any S3-compatible
//! endpoint) and `file://` locations. The delta-rs storage options map is
//! added with task 9.1 of the `v1-read-only-engine` change, when delta-rs
//! returns to the workspace.

mod credentials;
mod registry;

pub use registry::StorageRegistry;
