use crate::comparison::{AbsentReference, TableOrder};
use crate::judgement::Judgement;
use crate::store::Id;
use crate::test_stores::carried::{carried, judged, OLD};

/// The report ends with what fails nothing. A listing that is not printed could
/// not be told from one that is empty.
#[test]
fn the_report_ends_with_what_is_carried_as_it_is_and_with_every_row_out_of_the_old_order() {
    let ids = [1u8, 2, 3, 4, 5, 6, 7, 8].map(|byte| Id([byte; 32]));
    let (findings, counts, mut comparison) = judged(&OLD, &carried(&OLD).store());
    let reference = |old_event, new_event, known_by_a_former_id| AbsentReference {
        old_event,
        new_event,
        property: "relation.to_id".to_owned(),
        known_by_a_former_id,
    };
    comparison.carried_as_it_is.absent_references =
        vec![reference(ids[0], ids[1], true), reference(ids[2], ids[3], false)];
    comparison.carried_as_it_is.resolved_at_no_time = vec![ids[4]];
    let order = |component: &str, out_of_place, added_before| TableOrder {
        component: component.to_owned(),
        rows: 26,
        out_of_place,
        added_before,
    };
    comparison.row_order = vec![
        order("notification", vec![(ids[5], ids[6])], None),
        order("message", vec![], Some(vec![ids[7]])),
        order("formerid", vec![], Some(vec![])),
    ];
    let report = Judgement { findings, counts, comparison: Some(comparison), census: None }.to_string();
    let ending = format!(
        "\
References to records that the old store does not hold: the old event, the new event, the property, whether a former id knows the record
  {}\t{}\trelation.to_id\tknown
  {}\t{}\trelation.to_id\tnot known
Old messages that are resolved by their status and at no time
  {}
Rows out of the old order, which fail nothing: the component, how many of its rows
  notification\t1 of 26
    {}\t{}
  message\t0 of 26
  message\t1 added rows before one that was there
    -\t{}
  formerid\t0 of 26
  formerid\t0 added rows before one that was there
",
        ids[0], ids[1], ids[2], ids[3], ids[4], ids[5], ids[6], ids[7]
    );
    assert!(report.ends_with(&ending), "{report}");
}
