# octopus-storage

Object storage access for every octopus-mpp process.

**Single responsibility:** turn the `[storage.s3]` section of the process
configuration (endpoint, region, credentials, path-style and allow-HTTP flags)
into the two forms the engine needs: a DataFusion `ObjectStoreRegistry` that
resolves `s3://` (MinIO or any S3-compatible endpoint) and `file://`
locations, and the delta-rs storage options map, so that Parquet scans, schema
inference, and Delta log reads all use the same endpoint and credentials. The
registry is installed in the scheduler runtime and in the executor runtime
alike. Storage credentials never come from SQL.

`StorageRegistry` is the first form. The options map is added with task 9.1 of
`v1-read-only-engine`, together with delta-rs.

When `[storage.s3]` has no keys, the credentials come from the standard `AWS_*`
variables (static keys, web identity, container credentials) or the instance
metadata service. No other `AWS_*` variable is read, so the environment cannot
change the endpoint or the region.

Depends on `octopus-config`. Used by `octopus-catalog`, `octopus-codec`,
`octopus-session`, `octopus-scheduler`, and `octopus-executor`.
