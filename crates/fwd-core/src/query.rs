//! Small helpers for building Ankurah selections with typed `EntityId` literals. A string literal
//! in a `Ref` predicate once missed live updates (Ankurah issue #259), and a typed one did not;
//! 0.10.2 casts the string to the property's type, which no test here shows.

use ankurah::ankql::ast::{ComparisonOperator, Expr, Parsed, PathExpr, Predicate, Selection};
use ankurah::ankql::parser::parse_selection;
use ankurah::{EntityId, Value};
use anyhow::Result;

/// `predicate` with each `?` bound, in order, to a typed EntityId literal.
pub fn with_ids(predicate: &str, ids: &[EntityId]) -> Result<Selection<Parsed>> {
    let mut selection = parse_selection(predicate)?;
    selection.predicate = selection.predicate.populate(ids.iter().map(|id| Expr::Literal(Value::Ref(*id))))?;
    Ok(selection)
}

pub fn with_id(predicate: &str, id: EntityId) -> Result<Selection<Parsed>> {
    with_ids(predicate, &[id])
}

/// `predicate` with its one `?` bound to a string literal, whatever characters it holds (a file
/// path with `/`, say); splicing text into a predicate is what `literal` guards against.
pub fn with_string(predicate: &str, s: &str) -> Result<Selection<Parsed>> {
    let mut selection = parse_selection(predicate)?;
    selection.predicate = selection.predicate.populate(std::iter::once(Expr::Literal(Value::String(s.to_string()))))?;
    Ok(selection)
}

/// `predicate` with each `?` bound, in order, to a string literal of `values`, whatever characters
/// each holds.
pub fn with_strings(predicate: &str, values: &[&str]) -> Result<Selection<Parsed>> {
    let mut selection = parse_selection(predicate)?;
    selection.predicate =
        selection.predicate.populate(values.iter().map(|s| Expr::Literal(Value::String(s.to_string()))))?;
    Ok(selection)
}

/// Every record a selection with this predicate is made from.
pub(crate) fn selecting(predicate: Predicate<Parsed>) -> Selection<Parsed> {
    Selection { predicate, order_by: None, limit: None }
}

/// `<field> <operator> <value>`, with the value a typed literal: a string literal compared with a
/// `Ref` field once missed live updates (Ankurah issue #259); 0.10.2 casts it to the property's
/// type, which no test here shows.
pub(crate) fn comparing(field: &str, operator: ComparisonOperator, value: Value) -> Predicate<Parsed> {
    Predicate::Comparison {
        left: Box::new(Expr::Path(PathExpr::simple(field))),
        operator,
        right: Box::new(Expr::Literal(value)),
    }
}

/// The values of the text `field` that start with `prefix`, an ASCII text: from `prefix` up to,
/// not including, the text whose last character is the one after `prefix`'s. The store compares
/// text by its bytes (SQLite's binary collation), as Ankurah does where it reads a predicate
/// itself, and in that order the texts that start with `prefix` are exactly those of that range.
pub(crate) fn starting(field: &str, prefix: &str) -> Predicate<Parsed> {
    let Some((&last, rest)) = prefix.as_bytes().split_last() else { return Predicate::True };
    let rest = std::str::from_utf8(rest).expect("an ASCII text's bytes before its last are ASCII");
    let after = format!("{rest}{}", char::from(last + 1));
    let from = comparing(field, ComparisonOperator::GreaterThanOrEqual, Value::String(prefix.to_string()));
    let before = comparing(field, ComparisonOperator::LessThan, Value::String(after));
    Predicate::And(Box::new(from), Box::new(before))
}

/// A string literal safe to splice into a predicate: only the characters handles, statuses and
/// base64 ids use are allowed, so no quoting is needed.
pub fn literal(s: &str) -> Result<String> {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')) {
        Ok(s.to_string())
    } else {
        anyhow::bail!("`{s}` may only contain letters, digits, `_`, `-`, `.` and `:`")
    }
}

/// `selection`'s predicate evaluated on one row, whose properties `row` gives by their dotted paths
/// (`context.to`), as an engine that evaluates a predicate row by row evaluates it: what the
/// predicates' tests read.
#[cfg(test)]
pub(crate) fn evaluate(
    selection: &Selection<Parsed>,
    row: &[(&str, Value)],
) -> Result<bool, ankurah::core::selection::filter::Error> {
    use ankurah::core::selection::filter::{evaluate_predicate, ValueLookup};
    struct Row<'a>(&'a [(&'a str, Value)]);
    impl ValueLookup<Parsed> for Row<'_> {
        fn value_at(&self, path: &PathExpr) -> Option<Value> {
            let path = path.to_string();
            self.0.iter().find(|(at, _)| *at == path).map(|(_, value)| value.clone())
        }
    }
    evaluate_predicate(&Row(row), &selection.predicate)
}
