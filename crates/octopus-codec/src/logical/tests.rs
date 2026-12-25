use datafusion::assert_batches_eq;
use datafusion::datasource::file_format::csv::CsvFormatFactory;
use datafusion_proto::logical_plan::AsLogicalPlan;
use datafusion_proto::protobuf::LogicalPlanNode;

use super::*;
use crate::test_support::session_with_parquet_table;

fn codec() -> OctopusLogicalCodec {
    OctopusLogicalCodec::new(&StorageConfig::default())
}

#[tokio::test]
async fn a_parquet_scan_survives_the_round_trip() {
    let (ctx, _dir) = session_with_parquet_table().await;
    let query = ctx.sql("SELECT name FROM t WHERE id > 1 ORDER BY id");
    let plan = query.await.unwrap().into_optimized_plan().unwrap();

    let node = LogicalPlanNode::try_from_logical_plan(&plan, &codec()).unwrap();
    let mut bytes = Vec::new();
    node.try_encode(&mut bytes).unwrap();
    let decoded = LogicalPlanNode::try_decode(&bytes)
        .unwrap()
        .try_into_logical_plan(&ctx.task_ctx(), &codec())
        .unwrap();

    assert_eq!(
        decoded.display_indent().to_string(),
        plan.display_indent().to_string()
    );
    let result = ctx.execute_logical_plan(decoded).await.unwrap();
    assert_batches_eq!(
        [
            "+------+", "| name |", "+------+", "| b    |", "| c    |", "+------+"
        ],
        &result.collect().await.unwrap()
    );
}

/// DataFusion serializes a Parquet scan itself, so the test above never
/// reaches Ballista's codec. A file format does: only Ballista's codec writes
/// which of its formats it used. Not Parquet: that is how an empty buffer reads.
#[test]
fn a_file_format_goes_through_ballistas_codec() {
    let mut bytes = Vec::new();
    codec()
        .try_encode_file_format(&mut bytes, Arc::new(CsvFormatFactory::new()))
        .unwrap();
    let ballista = BallistaLogicalExtensionCodec::default();
    let ctx = TaskContext::default();
    for codec in [&codec() as &dyn LogicalExtensionCodec, &ballista] {
        let decoded = codec.try_decode_file_format(&bytes, &ctx).unwrap();
        assert_eq!(decoded.get_ext(), "csv");
    }
}
