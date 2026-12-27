use crate::findings::Check;
use crate::test_stores::small_store::{faults_after, findings_after, without_its_key, Things};

#[test]
fn a_store_laid_out_as_the_engine_lays_it_out_has_no_fault() {
    assert_eq!(faults_after(&Things::new(), ""), [].into());
}

#[test]
fn a_column_that_does_not_hold_the_present_value_is_a_fault_of_whatever_kind_it_is() {
    let things = Things::new();
    for (column, held) in [
        ("name", "'three'"),
        ("name", "NULL"),
        ("count", "4"),
        ("count", "'3'"),
        ("done", "1"),
        ("maker", "'nobody'"),
        ("tags", "jsonb('[\"a\"]')"),
        // The engine keeps JSON in SQLite's binary form alone.
        ("tags", "'[\"a\",{\"b\":1}]'"),
        ("tags", "x'00ff'"),
        ("body", "'Some word'"),
    ] {
        let sql = format!(r#"UPDATE "thing" SET "{column}" = {held} WHERE "id" = '{}'"#, things.first);
        assert_eq!(faults_after(&things, &sql), [Check::ColumnNotThePresentValue].into(), "{column} = {held}");
    }
}

#[test]
fn a_column_of_json_that_gives_a_key_twice_is_a_fault_though_the_last_is_as_it_is_at_present() {
    let things = Things::new();
    // A selection by the path to `b` finds the first.
    let sql = format!(r#"UPDATE "thing" SET "tags" = jsonb('["a",{{"b":2,"b":1}}]') WHERE "id" = '{}'"#, things.first);
    assert_eq!(faults_after(&things, &sql), [Check::ColumnNotThePresentValue].into());
}

#[test]
fn a_column_with_a_value_that_the_record_cleared_is_a_fault() {
    let things = Things::new();
    let sql = format!(r#"UPDATE "thing" SET "tags" = jsonb('1') WHERE "id" = '{}'"#, things.second);
    assert_eq!(faults_after(&things, &sql), [Check::ColumnNotThePresentValue].into());
}

#[test]
fn a_present_value_without_a_column_is_a_fault() {
    let things = Things::new();
    let sql = r#"DELETE FROM "_ankurah_sqlite_column_map" WHERE "column_name" = 'count'"#;
    assert_eq!(faults_after(&things, sql), [Check::PresentValueWithoutColumn, Check::ColumnOfNoProperty].into());
    let dropped = r#"ALTER TABLE "thing" DROP COLUMN "count""#;
    // The engine cannot write a generated column, whatever it says.
    let generated = format!(r#"{dropped}; ALTER TABLE "thing" ADD COLUMN "count" GENERATED ALWAYS AS (3)"#);
    for sql in [dropped, &generated] {
        assert_eq!(faults_after(&things, sql), [Check::PresentValueWithoutColumn].into(), "{sql}");
    }
}

#[test]
fn a_column_that_the_map_of_columns_does_not_name_is_a_fault() {
    for column in [r#""kept""#, r#""kept" TEXT NOT NULL DEFAULT ''"#, r#""kept" GENERATED ALWAYS AS ("name")"#] {
        let sql = format!(r#"ALTER TABLE "thing" ADD COLUMN {column}"#);
        assert_eq!(faults_after(&Things::new(), &sql), [Check::ColumnOfNoProperty].into(), "{column}");
    }
}

#[test]
fn a_property_that_the_map_of_columns_spells_in_a_second_way_is_a_fault() {
    let sql = r#"ALTER TABLE "thing" ADD COLUMN "other"; UPDATE "thing" SET "other" = "count";
                 INSERT INTO "_ankurah_sqlite_column_map" SELECT "model_key", ' ' || "property_key", 'other'
                 FROM "_ankurah_sqlite_column_map" WHERE "column_name" = 'count'"#;
    let expected = [Check::Undecodable, Check::ColumnOfNoProperty];
    assert_eq!(faults_after(&Things::new(), sql), expected.into());
}

#[test]
fn a_record_s_id_that_the_map_of_columns_puts_elsewhere_is_a_fault() {
    let sql = r#"UPDATE "_ankurah_sqlite_column_map" SET "column_name" = 'key' WHERE "column_name" = 'id'"#;
    assert_eq!(faults_after(&Things::new(), sql), [Check::IdInAnotherColumn].into());
}

#[test]
fn a_record_s_id_that_the_map_of_columns_does_not_have_is_no_fault() {
    let sql = r#"DELETE FROM "_ankurah_sqlite_column_map" WHERE "column_name" = 'id'"#;
    assert_eq!(faults_after(&Things::new(), sql), [].into());
}

#[test]
fn a_membership_that_the_engine_s_list_lacks_or_has_beside_is_a_fault() {
    let things = Things::new();
    let gone = format!(r#"DELETE FROM "_ankurah_entity_model" WHERE "entity_id" = '{}'"#, things.first);
    assert_eq!(faults_after(&things, &gone), [Check::MembershipRowsNotOfEvents].into());
    let more = format!(
        r#"INSERT INTO "_ankurah_entity_model" SELECT '{}', "model_key" FROM "_ankurah_sqlite_model_map"
           WHERE "materialization_table_name" = '_ankurah_model'"#,
        things.first
    );
    assert_eq!(faults_after(&things, &more), [Check::MembershipRowsNotOfEvents].into());
}

#[test]
fn a_component_s_table_without_a_member_or_with_a_stranger_is_a_fault() {
    let things = Things::new();
    let gone = format!(r#"DELETE FROM "thing" WHERE "id" = '{}'"#, things.first);
    assert_eq!(faults_after(&things, &gone), [Check::TableRowsNotTheMembers].into());
    let more = format!(r#"INSERT INTO "thing" ("id") VALUES ('{}')"#, ankurah::EntityId::from_bytes([1; 32]));
    assert_eq!(faults_after(&things, &more), [Check::TableRowsNotTheMembers].into());
    assert_eq!(
        faults_after(&things, r#"DROP TABLE "thing""#),
        [Check::TableRowsNotTheMembers].into(),
        "a component whose table is not there"
    );
}

#[test]
fn a_member_s_row_that_stands_twice_does_not_make_up_for_one_that_is_missing() {
    let things = Things::new();
    let sql = format!(
        r#"{} DELETE FROM "thing" WHERE "id" = '{}'; INSERT INTO "thing" SELECT * FROM "thing""#,
        without_its_key("thing"),
        things.first
    );
    assert_eq!(faults_after(&things, &sql), [Check::TableRowsNotTheMembers].into());
}

#[test]
fn a_member_s_row_that_stands_twice_is_a_fault_though_none_is_missing() {
    let sql = format!(r#"{} INSERT INTO "thing" SELECT * FROM "thing""#, without_its_key("thing"));
    assert_eq!(faults_after(&Things::new(), &sql), [Check::TableRowsNotTheMembers].into());
}

#[test]
fn a_state_a_membership_a_component_s_table_or_a_column_that_the_engine_s_tables_give_twice_is_a_fault() {
    let things = Things::new();
    for (table, row) in [
        ("_ankurah_entity", format!(r#""id" = '{}'"#, things.first)),
        ("_ankurah_entity_model", format!(r#""entity_id" = '{}'"#, things.first)),
        ("_ankurah_sqlite_model_map", r#""materialization_table_name" = 'thing'"#.to_owned()),
        ("_ankurah_sqlite_column_map", r#""column_name" = 'count'"#.to_owned()),
    ] {
        let sql = format!(r#"{} INSERT INTO "{table}" SELECT * FROM "{table}" WHERE {row}"#, without_its_key(table));
        assert_eq!(faults_after(&things, &sql), [Check::RecordedTwice].into(), "{table}");
    }
}

#[test]
fn a_component_labelled_as_a_built_in_one_is_called_has_findings_of_its_own() {
    let things = Things::of_a_component_labelled("property");
    let first = things.first;
    let both = r#""materialization_table_name" IN ('_ankurah_property', 'thing')"#;
    let [map, columns] = ["_ankurah_sqlite_model_map", "_ankurah_sqlite_column_map"];
    for (check, sql) in [
        (
            Check::RecordedTwice,
            format!(r#"{} INSERT INTO "{map}" SELECT * FROM "{map}" WHERE {both}"#, without_its_key(map)),
        ),
        (
            Check::MembershipRowsNotOfEvents,
            format!(
                r#"UPDATE "_ankurah_entity_model" SET "model_key" = (SELECT "model_key" FROM "{map}"
                   WHERE "materialization_table_name" = '_ankurah_property') WHERE "entity_id" = '{first}'"#
            ),
        ),
        (
            Check::TableRowsNotTheMembers,
            format!(r#"DELETE FROM "thing" WHERE "id" = '{first}'; DELETE FROM "_ankurah_property" WHERE "rowid" = 1"#),
        ),
        (
            Check::IdInAnotherColumn,
            format!(
                r#"UPDATE "_ankurah_sqlite_column_map" SET "column_name" = 'key'
                   WHERE "column_name" = 'id' AND "model_key" IN (SELECT "model_key" FROM "{map}" WHERE {both})"#
            ),
        ),
        (
            Check::RecordedTwice,
            format!(
                r#"{} INSERT INTO "{columns}" SELECT "keys"."model_key", "property_key", "column_name"
                   FROM "{columns}", (SELECT "model_key" FROM "{map}" WHERE {both}) AS "keys", (VALUES (1), (2))
                   WHERE "column_name" = 'count'"#,
                without_its_key(columns)
            ),
        ),
    ] {
        let found = findings_after(&things, &sql);
        let checks: Vec<Check> = found.iter().map(|finding| finding.check).collect();
        assert_eq!(checks, [check, check], "{found:?}");
    }
}

#[test]
fn two_properties_of_one_name_have_findings_of_their_own() {
    let mut things = Things::new();
    things.rename_property("done", "count");
    let columns = "_ankurah_sqlite_column_map";
    let both = r#""column_name" IN ('count', 'count_2')"#;
    let mut names = ["count", "done"].map(|property| format!("thing.count {}", things.properties[property]));
    names.sort();
    let twice =
        format!(r#"{} INSERT INTO "{columns}" SELECT * FROM "{columns}" WHERE {both}"#, without_its_key(columns));
    let without = format!(r#"DELETE FROM "{columns}" WHERE {both}"#);
    let of_component = names.clone().map(|name| format!("thing {}: {name}", things.component)).to_vec();
    let of_each_record = [things.first, things.second].map(|_| names.clone().map(|name| format!("thing: {name}")));
    for (check, sql, expected) in [
        (Check::RecordedTwice, twice, of_component),
        (Check::PresentValueWithoutColumn, without, of_each_record.concat()),
    ] {
        let found = findings_after(&things, &sql).into_iter().filter(|finding| finding.check == check);
        let named: Vec<String> = found.map(|finding| finding.name.unwrap()).collect();
        assert_eq!(named, expected, "{sql}");
    }
}

#[test]
fn a_table_that_no_component_has_is_a_fault() {
    let sql = r#"CREATE TABLE "things_kept" ("id" TEXT)"#;
    assert_eq!(faults_after(&Things::new(), sql), [Check::TableOfNoComponent].into());
}

#[test]
fn a_table_or_a_column_named_after_an_id_is_a_fault() {
    let things = Things::new();
    let digits = |id: ankurah::EntityId| {
        let bits: String = id.to_bytes().iter().map(|byte| format!("{byte:08b}")).collect();
        let digit =
            |at: usize| char::from_digit(u32::from_str_radix(&bits[at * 5..at * 5 + 5], 2).unwrap(), 32).unwrap();
        (0..8).map(digit).collect::<String>()
    };
    let table = format!("m_{}", digits(things.component));
    let sql = format!(
        r#"ALTER TABLE "thing" RENAME TO "{table}"; UPDATE "_ankurah_sqlite_model_map"
           SET "materialization_table_name" = '{table}' WHERE "materialization_table_name" = 'thing'"#
    );
    assert_eq!(faults_after(&things, &sql), [Check::NamedAfterAnId].into());
    let column = format!("p_{}", digits(things.properties["count"]));
    let sql = format!(
        r#"ALTER TABLE "thing" RENAME COLUMN "count" TO "{column}"; UPDATE "_ankurah_sqlite_column_map"
           SET "column_name" = '{column}' WHERE "column_name" = 'count'"#
    );
    assert_eq!(faults_after(&things, &sql), [Check::NamedAfterAnId].into());
}
