use super::longest_rising_run;
use crate::carried::{carried, judged, partner, OLD};
use crate::store::Component;

#[test]
fn two_rows_exchanged_are_listed_under_their_table_and_fail_nothing() {
    let message = OLD.catalog.labelled("message").next().unwrap();
    let mut new = carried(&OLD);
    let rows = new.order.get_mut(&Component::Defined(partner(message))).unwrap();
    let at = rows.len() - 2;
    let (first, second) = (rows[at], rows[at + 1]);
    rows.swap(at, at + 1);
    let (found, _, comparison) = judged(&OLD, &new.store());
    assert_eq!(found, []);
    let moved: Vec<_> = comparison.row_order.iter().filter(|order| !order.out_of_place.is_empty()).collect();
    let [order] = moved[..] else { panic!("{moved:?}") };
    assert_eq!((order.component.as_str(), order.rows, order.out_of_place.len()), ("message", 27, 1));
    assert!([first, second].contains(&order.out_of_place[0].1));
}

#[test]
fn the_longest_rising_run_leaves_out_the_fewest() {
    let kept = |numbers: &[usize]| longest_rising_run(numbers).iter().map(|at| numbers[*at]).collect::<Vec<_>>();
    assert!(kept(&[]).is_empty());
    assert_eq!(kept(&[0, 1, 2]), [0, 1, 2]);
    assert_eq!(kept(&[3, 0, 1, 2]), [0, 1, 2]);
    assert_eq!(kept(&[1, 2, 3, 0]), [1, 2, 3]);
    assert_eq!(kept(&[2, 1, 0]).len(), 1);
}
