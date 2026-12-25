//! The Parquet table that the codec tests plan a scan of.

use datafusion::dataframe::DataFrameWriteOptions;
use datafusion::prelude::{ParquetReadOptions, SessionContext};
use tempfile::TempDir;

/// A session with the Parquet table `t(id, name)` of three rows. The table
/// lives in the returned directory.
pub(crate) async fn session_with_parquet_table() -> (SessionContext, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.parquet");
    let path = path.to_str().unwrap();
    let ctx = SessionContext::new();
    ctx.sql("SELECT * FROM (VALUES (1, 'a'), (2, 'b'), (3, 'c')) AS v(id, name)")
        .await
        .unwrap()
        .write_parquet(path, DataFrameWriteOptions::new(), None)
        .await
        .unwrap();
    ctx.register_parquet("t", path, ParquetReadOptions::default())
        .await
        .unwrap();
    (ctx, dir)
}
