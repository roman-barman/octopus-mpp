use ballista_core::execution_plans::UnresolvedShuffleExec;
use datafusion::assert_batches_eq;
use datafusion::physical_plan::{Partitioning, collect, displayable};
use datafusion::prelude::SessionContext;
use datafusion_proto::physical_plan::AsExecutionPlan;
use datafusion_proto::protobuf::PhysicalPlanNode;

use super::*;
use crate::test_support::session_with_parquet_table;

/// Sends a plan through bytes, as from the scheduler to an executor.
fn round_trip(plan: &Arc<dyn ExecutionPlan>, ctx: &SessionContext) -> Arc<dyn ExecutionPlan> {
    let codec = || OctopusPhysicalCodec::new(&StorageConfig::default());
    let node = PhysicalPlanNode::try_from_physical_plan(Arc::clone(plan), &codec()).unwrap();
    let mut bytes = Vec::new();
    node.try_encode(&mut bytes).unwrap();
    PhysicalPlanNode::try_decode(&bytes)
        .unwrap()
        .try_into_physical_plan(&ctx.task_ctx(), &codec())
        .unwrap()
}

fn text(plan: &Arc<dyn ExecutionPlan>) -> String {
    displayable(plan.as_ref()).indent(true).to_string()
}

#[tokio::test]
async fn a_parquet_scan_survives_the_round_trip() {
    let (ctx, _dir) = session_with_parquet_table().await;
    let query = ctx.sql("SELECT name FROM t WHERE id > 1 ORDER BY id");
    let plan = query.await.unwrap().create_physical_plan().await.unwrap();

    let decoded = round_trip(&plan, &ctx);

    assert!(text(&plan).contains("file_type=parquet"), "{}", text(&plan));
    assert_eq!(text(&decoded), text(&plan));
    assert_batches_eq!(
        [
            "+------+", "| name |", "+------+", "| b    |", "| c    |", "+------+"
        ],
        &collect(decoded, ctx.task_ctx()).await.unwrap()
    );
}

/// DataFusion serializes a Parquet scan itself, so the test above never
/// reaches Ballista's codec. A shuffle node does.
#[tokio::test]
async fn a_ballista_node_goes_through_ballistas_codec() {
    let (ctx, _dir) = session_with_parquet_table().await;
    let schema = Arc::clone(ctx.table("t").await.unwrap().schema().inner());
    let partitioning = Partitioning::UnknownPartitioning(4);
    let plan: Arc<dyn ExecutionPlan> =
        Arc::new(UnresolvedShuffleExec::new(7, schema, partitioning));

    let decoded = round_trip(&plan, &ctx);

    let shuffle = decoded.downcast_ref::<UnresolvedShuffleExec>().unwrap();
    assert_eq!(shuffle.stage_id, 7);
    assert_eq!(shuffle.schema(), plan.schema());
    assert_eq!(shuffle.properties().partitioning.partition_count(), 4);
}
