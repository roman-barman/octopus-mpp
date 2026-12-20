# octopus-storage

Object storage access for every octopus-mpp process.

**Single responsibility:** turn the `[storage.s3]` section of the process
configuration (endpoint, region, credentials, path-style and allow-HTTP flags)
into object stores. `StorageRegistry` is a DataFusion `ObjectStoreRegistry`
that resolves `s3://` (any S3-compatible endpoint) and `file://` locations, so
that Parquet scans, schema inference, and Delta log reads all use the same
endpoint and credentials. It is installed in the scheduler runtime and in the
executor runtime alike. Storage credentials never come from SQL.

The credential source is chosen once, when the process creates the registry:

1. the keys of `[storage.s3]`;
2. the standard `AWS_*` variables: static keys, then web identity, then
   container credentials. The first source with a required variable set must be
   complete, otherwise the registry is not created;
3. the instance metadata service, only against AWS itself. A custom `endpoint`
   without credentials from 1 or 2 is refused.

No other `AWS_*` variable is read, so the environment cannot change the
endpoint or the region. Without `[storage.s3]` none is read at all.

Depends on `octopus-config`. Used by `octopus-catalog`, `octopus-codec`,
`octopus-session`, `octopus-scheduler`, and `octopus-executor`.
