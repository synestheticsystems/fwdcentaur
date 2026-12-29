//! What a selection reads. fwd's lists are read from the tables the engine keeps for components and not
//! from the states, so a store with right events and a wrong column answers wrongly.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value as Sql;

use crate::findings::{Check, Findings, Side};
use crate::raw_bytes::json_text;
use crate::store::{
    name_of_row, property_of_column, Column, ColumnKind, Component, FileError, Format, Id, NewFormat, Property, Record,
    Store, StoreFile, Value, PROPERTY_COLUMNS,
};

/// Whether every table is the engine's or a component's, in a store of either format.
pub fn check_tables(store: &Store, file: &StoreFile, side: Side, findings: &mut Findings) -> Result<(), FileError> {
    let named: BTreeSet<&str> = store.tables.values().map(|table| table.name.as_str()).collect();
    for table in file.other_tables(side)? {
        if !named.contains(table.as_str()) {
            findings.in_store(Check::TableOfNoComponent, side, None, Some(table));
        }
    }
    Ok(())
}

/// Whether the new store's rows say what its events and states do: which record is in which component,
/// and in each component's table every present value of every member.
pub fn check_rows(store: &Store, file: &StoreFile, findings: &mut Findings) -> Result<(), FileError> {
    check_memberships(store, findings);
    let columns = columns_by_component(store, file, findings)?;
    let none = BTreeMap::new();
    let mut members: BTreeMap<Component, BTreeSet<Id>> = BTreeMap::new();
    for (id, record) in &store.records {
        for component in &record.components {
            members.entry(*component).or_default().insert(*id);
        }
    }
    for component in store.tables.keys() {
        members.entry(*component).or_default();
    }
    for (component, expected) in &members {
        let name = store.catalog.name_of_component(*component);
        let ids = store.tables.get(component).map(|table| table.ids.as_slice()).unwrap_or_default();
        if ids.len() != expected.len() || ids.iter().copied().collect::<BTreeSet<_>>() != *expected {
            findings.in_store(Check::TableRowsNotTheMembers, Side::New, None, Some(name));
        }
        if let Some(table) = store.tables.get(component) {
            let columns = columns.get(component).unwrap_or(&none);
            check_table(store, file, *component, &table.name, columns, findings)?;
        }
    }
    Ok(())
}

fn check_memberships(store: &Store, findings: &mut Findings) {
    let listed = store.memberships.iter();
    let listed: BTreeSet<(Id, Component)> =
        listed.flat_map(|(component, ids)| ids.iter().map(|id| (*id, *component))).collect();
    let records = store.records.iter();
    let added = records.flat_map(|(id, record)| record.components.iter().map(|component| (*id, *component))).collect();
    for (id, component) in listed.symmetric_difference(&added) {
        let name = store.catalog.name_of_component(*component);
        findings.in_store(Check::MembershipRowsNotOfEvents, Side::New, Some(*id), Some(name));
    }
}

/// The column of the record's own id in the table of every component.
const ID_COLUMN: &str = "id";

/// The column of each property in the table of each component. The record's own id, which the rows are found by, is
/// not among them. The engine's map has a row for it too, and one that is missing is no fault: the engine writes it
/// when it opens the table.
type Columns = BTreeMap<Component, BTreeMap<Property, String>>;

fn columns_by_component(store: &Store, file: &StoreFile, findings: &mut Findings) -> Result<Columns, FileError> {
    let mut columns = Columns::new();
    for (place, row) in (1..).zip(file.property_columns()?) {
        match (NewFormat::component(&row.component), property_of_column(&row.property)) {
            (Ok(component), Ok(Some(property))) => {
                if columns.entry(component).or_default().insert(property, row.column).is_some() {
                    let catalog = &store.catalog;
                    let name =
                        format!("{}: {}", catalog.name_of_component(component), catalog.name_with_id_of(property));
                    findings.in_store(Check::RecordedTwice, Side::New, None, Some(name));
                }
            }
            (Ok(_), Ok(None)) if row.column == ID_COLUMN => {}
            (Ok(component), Ok(None)) => {
                let name = format!("{}: {}", store.catalog.name_of_component(component), row.column);
                findings.in_store(Check::IdInAnotherColumn, Side::New, None, Some(name));
            }
            (Err(error), _) | (_, Err(error)) => {
                let name =
                    format!("{}, a key of the column {}: {error}", name_of_row(PROPERTY_COLUMNS, place), row.column);
                findings.in_store(Check::Undecodable, Side::New, None, Some(name));
            }
        }
    }
    Ok(columns)
}

fn check_table(
    store: &Store,
    file: &StoreFile,
    component: Component,
    table: &str,
    columns: &BTreeMap<Property, String>,
    findings: &mut Findings,
) -> Result<(), FileError> {
    if matches!(component, Component::Defined(id) if is_named_after(table, "m_", id)) {
        findings.in_store(Check::NamedAfterAnId, Side::New, None, Some(table.to_owned()));
    }
    for (property, column) in columns {
        if matches!(property, Property::Defined(id) if is_named_after(column, "p_", *id)) {
            findings.in_store(Check::NamedAfterAnId, Side::New, None, Some(format!("{table}.{column}")));
        }
    }
    // The engine gives a property its column's name before it adds the column.
    let present = file.columns_of(table)?;
    if present.is_empty() {
        return Ok(()); // A table that was never made. That its members are not in it is found above.
    }
    let named: BTreeSet<&str> = columns.values().map(String::as_str).chain([ID_COLUMN]).collect();
    for column in present.keys().filter(|column| !named.contains(column.as_str())) {
        findings.in_store(Check::ColumnOfNoProperty, Side::New, None, Some(format!("{table}.{column}")));
    }
    let read: Vec<(Property, &str)> = columns
        .iter()
        .filter(|(_, column)| present.get(*column) == Some(&ColumnKind::Written))
        .map(|(property, column)| (*property, column.as_str()))
        .collect();
    let selected: Vec<Column<'_>> =
        read.iter().map(|(property, name)| Column { name, holds_json: holds_json(store, *property) }).collect();
    for (id, held) in file.rows_of(table, &selected)? {
        let Some((id, record)) = Id::from_text(&id).and_then(|id| Some((id, store.records.get(&id)?))) else {
            continue; // A row of no record is no member's, which is found above.
        };
        let mut expected = present_values(record);
        for ((property, column), held) in read.iter().zip(held) {
            if !stands_for(&held, expected.remove(property)) {
                findings.in_store(
                    Check::ColumnNotThePresentValue,
                    Side::New,
                    Some(id),
                    Some(format!("{table}.{column}")),
                );
            }
        }
        for property in expected.into_keys() {
            let name = format!("{table}: {}", store.catalog.name_with_id_of(property));
            findings.in_store(Check::PresentValueWithoutColumn, Side::New, Some(id), Some(name));
        }
    }
    Ok(())
}

fn holds_json(store: &Store, property: Property) -> bool {
    match property {
        Property::Defined(id) => {
            store.catalog.properties.get(&id).is_some_and(|definition| definition.value_type.as_deref() == Some("json"))
        }
        Property::BuiltIn(_) => false,
    }
}

/// What a record has under a property at present, lent by its state: the row of every component it is in is held
/// against the same values.
enum Present<'a> {
    Value(&'a Value),
    /// The string of a collaborative text.
    Text(&'a str),
}

/// Every value a record has at present, its texts among them, as the engine writes them into the table of
/// each component the record is in.
fn present_values(record: &Record) -> BTreeMap<Property, Present<'_>> {
    let Some(state) = &record.state else { return BTreeMap::new() };
    let texts = state.texts.iter().map(|(key, text)| (Property::Defined(*key), Present::Text(text)));
    let values = state.values.iter();
    let values = values.filter_map(|(property, written)| Some((*property, Present::Value(written.value.as_ref()?))));
    texts.chain(values).collect()
}

/// Whether `held`, as SQLite gives it, is how the engine writes what is present; nothing stands as NULL.
fn stands_for(held: &Sql, present: Option<Present<'_>>) -> bool {
    let value = match present {
        None => return *held == Sql::Null,
        Some(Present::Text(text)) => return matches!(held, Sql::Text(held) if held == text),
        Some(Present::Value(value)) => value,
    };
    match (held, value) {
        (Sql::Text(held), Value::Text(text)) => held == text,
        (Sql::Text(held), Value::Reference(id)) => *held == id.to_string(),
        (Sql::Text(held), Value::Json(json)) => json_text::read(held.as_bytes()).is_ok_and(|held| held == *json),
        (Sql::Integer(held), Value::I16(number)) => *held == i64::from(*number),
        (Sql::Integer(held), Value::I32(number)) => *held == i64::from(*number),
        (Sql::Integer(held), Value::I64(number)) => held == number,
        (Sql::Integer(held), Value::Bool(truth)) => *held == i64::from(*truth),
        (Sql::Real(held), Value::F64(number)) => held.to_bits() == *number,
        (Sql::Blob(held), Value::Object(bytes) | Value::Binary(bytes)) => held == bytes,
        _ => false,
    }
}

/// Whether `name` is the one the engine makes up from an id where it does not know what the id's
/// definition is called: `prefix` and the first eight or more digits of the id in base 32. The name stays
/// with the store for life.
fn is_named_after(name: &str, prefix: &str, id: Id) -> bool {
    const DIGITS: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
    let bit = |at: usize| id.0.get(at / 8).is_some_and(|byte| byte >> (7 - at % 8) & 1 == 1);
    let digit = |at: usize| (0..5).fold(0, |digit, place| digit << 1 | usize::from(bit(at * 5 + place)));
    let digits: String = (0..52).map(|at| char::from(DIGITS[digit(at)])).collect();
    name.strip_prefix(prefix).is_some_and(|rest| rest.len() >= 8 && digits.starts_with(rest))
}

#[cfg(test)]
mod tests;
