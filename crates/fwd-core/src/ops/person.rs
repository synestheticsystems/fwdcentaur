//! A person signed in to a hosted server, as a principal of one of their projects. The server's
//! sign-in names the person by the id of their person record, which a principal carries as its
//! `auth_subject`; every client of the hosted server (the web app, the MCP endpoint) finds and
//! makes the person's principal by these rules, so that whichever a person comes in by first, they
//! are one principal in each project.

use crate::model::{Principal, PrincipalKind, PrincipalView};
use crate::project_graph::ProjectGraph;
use crate::query::with_string;
use anyhow::{bail, Result};

/// The handle a person's principal is made with: their email's local part (before the last `@`),
/// lowercased, with each character outside `a-z`, `0-9` and `-` made a `-`; `person` when that
/// leaves nothing.
pub fn person_handle(email: &str) -> String {
    let local = email.rsplit_once('@').map_or(email, |(local, _)| local);
    let handle: String = local
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' { c } else { '-' })
        .collect();
    if handle.is_empty() {
        "person".to_string()
    } else {
        handle
    }
}

/// The person principal of `graph`'s project whose `auth_subject` is `auth_subject`, the id of the
/// person's record on the hosted server, when there is one. Two are refused, since a person acts
/// as one.
pub async fn person_principal(graph: &ProjectGraph, auth_subject: &str) -> Result<Option<PrincipalView>> {
    let bound: Vec<PrincipalView> = graph.fetch(with_string("auth_subject = ?", auth_subject)?).await?;
    let mut people: Vec<PrincipalView> =
        bound.into_iter().filter(|p| p.kind().is_ok_and(|kind| kind == PrincipalKind::Human)).collect();
    if people.len() > 1 {
        bail!("{} people of this project carry the signed-in person's sign-in, and a person acts as one", people.len());
    }
    Ok(people.pop())
}

/// The person principal of `graph`'s project that `auth_subject` names ([`person_principal`]), made
/// now with `handle` and `display_name` when there is none, as `ensure_principal` makes the CLI's
/// person: active, with no role, and not yet belonging to the project, which a write there makes
/// it (`join`).
pub async fn ensure_person(
    graph: &ProjectGraph,
    auth_subject: &str,
    handle: &str,
    display_name: &str,
) -> Result<PrincipalView> {
    if let Some(found) = person_principal(graph, auth_subject).await? {
        return Ok(found);
    }
    let trx = graph.begin();
    let id = trx
        .create(&Principal {
            project: graph.project(),
            kind: PrincipalKind::Human,
            handle: handle.to_string(),
            display_name: display_name.to_string(),
            auth_subject: Some(auth_subject.to_string()),
            agent_role: None,
            active: true,
            member: Some(false),
            subject: None,
            succeeded_by: None,
            serves: None,
            last_active: None,
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(graph.get::<PrincipalView>(id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_persons_handle_is_their_email_addresss_local_part_in_the_characters_a_handle_takes() {
        assert_eq!(person_handle("Ada.Lovelace@example.com"), "ada-lovelace");
        assert_eq!(person_handle("ada+fwd@example.com"), "ada-fwd");
        assert_eq!(person_handle("\"a@b\"@example.com"), "-a-b-", "the local part ends at the last @");
        assert_eq!(person_handle("Åsa@example.com"), "-sa");
        assert_eq!(person_handle("no-address"), "no-address");
        for nothing in ["@example.com", ""] {
            assert_eq!(person_handle(nothing), "person", "{nothing:?}");
        }
    }
}
