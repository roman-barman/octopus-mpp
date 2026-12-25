# octopus-codec

What the scheduler and the executors must agree on over the cluster port.

**Single responsibility:** the two Ballista extension points that make a plan
produced on the scheduler executable on any executor: `OctopusLogicalCodec`
and `OctopusPhysicalCodec`, which serialize and deserialize plan nodes, and the
`OctopusOptions` DataFusion `ConfigExtension` that registers the
`octopus.user`, `octopus.role`, and `octopus.query_timeout` session options,
so that an executor keeps them when a session configuration is shipped to it.

The codecs arrive with the second half of task 2.5 and pass every call to
Ballista's default codecs at first; task 9.2 puts the Delta Lake branch in
front of them. Their constructors take the storage configuration, on the current assumption (design D8) that decoding a
Delta scan on an executor rebuilds its log store.

Depends on `octopus-config`, and may depend on `octopus-storage` once task 9.2
needs it, so that the executor can link it without the catalog, session, or
authentication crates. Used by
`octopus-session`, `octopus-scheduler`, and `octopus-executor`, which install
the codecs through Ballista's `override_logical_codec` and
`override_physical_codec` hooks and the options through its config producers.
