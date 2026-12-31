//! What fwd reads of an intention, whose title and description have moved to components of their own.

use fwd_core::intentions::IntentionParts;
use fwd_core::model::PlacementView;
use fwd_core::project_graph::text;

use super::whole::read_whole;
use super::*;

#[test]
fn fwd_reads_each_intention_whole_also_one_of_the_shape_before_the_commons_definitions() {
    let names = MadeStore::new();
    let intentions = former(&names, "cognition.intention");
    let former_shape = names.component("intention-graph.intention");
    let of_the_former_shape = intentions.iter().filter(|old| old.record.memberships.contains(&former_shape)).count();
    assert_eq!((intentions.len(), of_the_former_shape), (9, 3));
    let said = |(_, (_, title, description, _)): &(PlacementView, IntentionParts)| {
        [json!(text(title.title()).unwrap()), json!(text(description.description()).unwrap())]
    };
    assert_eq!(read_whole(&intentions, ["title", "description"], said), []);
}
