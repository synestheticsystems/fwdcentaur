use super::{DefinitionTable, DefinitionTableError, Kind, Road};

const TABLE: &[u8] = include_bytes!("../definitions.tsv");

#[test]
fn the_table_kept_beside_the_tests_is_the_one_the_judge_knows() {
    let table = DefinitionTable::read(TABLE).unwrap();
    let of = |road, kind| table.lines().iter().filter(|line| line.road == road && line.kind == kind).count();
    let kinds = [Kind::Component, Kind::Property, Kind::Declaration, Kind::Edge];
    assert_eq!(kinds.map(|kind| of(Road::LabelAndName, kind)), [32, 75, 75, 20]);
    assert_eq!(kinds.map(|kind| of(Road::AnotherLabel, kind)), [1, 0, 0, 0]);
    assert_eq!(kinds.map(|kind| of(Road::Moved, kind)), [0, 2, 2, 0]);
    assert_eq!(kinds.map(|kind| of(Road::Dropped, kind)), [0, 11, 11, 0]);
}

#[test]
fn a_table_with_one_byte_changed_is_refused() {
    let mut other = TABLE.to_vec();
    *other.last_mut().unwrap() = b' ';
    assert!(matches!(DefinitionTable::read(&other), Err(DefinitionTableError::AnotherTable(_))));
}

#[test]
fn a_line_that_is_not_of_its_shape_is_named() {
    let text = std::str::from_utf8(TABLE).unwrap();
    let without_id = text.replacen("ZXPIPpw1Dtz_6OcP7C8V0ARvlRH9KHo0tEcmW_Sf3mg", "", 1);
    assert!(matches!(DefinitionTable::parse(without_id.as_bytes()), Err(DefinitionTableError::Line(2))));
    assert!(matches!(DefinitionTable::parse(b"another header\n"), Err(DefinitionTableError::Line(1))));
}
