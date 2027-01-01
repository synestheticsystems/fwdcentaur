//! A person signed in to a server that shares its node among people, as a principal of one of their
//! projects. The server's sign-in names the person by the id of their person record, which their
//! principal in each project carries as its `auth_subject`. Every client of such a server finds and
//! makes that principal by the one rule here, whichever a person comes in by first. A project made for a
//! person has it from the first ([`ProjectGraph::create_owned`]). In one that has none, two clients that
//! make it at once can each make one, which their callers have to prevent ([`ensure_principal`]).

use crate::model::{Principal, PrincipalKind, PrincipalView, Project};
use crate::ops;
use crate::project_graph::ProjectGraph;
use ankurah::{EntityId, Ref, View};
use anyhow::Result;

/// Several people of one project carry the sign-in that was asked for, so which of them the signed-in
/// person acts as is not known.
#[derive(Debug, thiserror::Error)]
#[error(
    "{} people of this project carry the signed-in person's sign-in, {}, and a person acts as one",
    .principals.len(),
    .principals.iter().map(EntityId::to_base64).collect::<Vec<_>>().join(" and ")
)]
pub struct SeveralPeople {
    /// Each of the principals that carry it.
    pub principals: Vec<EntityId>,
}

/// The handle a person's principal is made with: their email's local part (before the last `@`),
/// lowercased, with each character outside `a-z`, `0-9` and `-` made a `-`; `person` when that leaves
/// nothing.
pub fn handle(email: &str) -> String {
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

/// The person among the principals of `graph`'s project whose `auth_subject` is `auth_subject`, when
/// there is one. Two are refused ([`SeveralPeople`]), since a person acts as one, and so is a project
/// with a principal whose sign-in cannot be read, since it may be the person's. The person is chosen
/// among the project's principals, not selected by `auth_subject`: in a store where no principal has
/// one, SQLite's engine would read every record to answer (`project_graph::held`).
pub async fn principal(graph: &ProjectGraph, auth_subject: &str) -> Result<Option<PrincipalView>> {
    let mut people = Vec::new();
    for principal in ops::principals(graph).await? {
        if principal.auth_subject()?.as_deref() == Some(auth_subject) && principal.kind()? == PrincipalKind::Human {
            people.push(principal);
        }
    }
    if people.len() > 1 {
        return Err(SeveralPeople { principals: people.iter().map(View::id).collect() }.into());
    }
    Ok(people.pop())
}

/// The person `auth_subject` names in `graph`'s project ([`principal`]), made now with `handle` and
/// `display_name` when there is none, as [`ops::ensure_principal`] makes the command line's person:
/// active, with no role, and not yet belonging to the project, which a write there makes them do
/// ([`ops::join`]).
///
/// It looks, and then writes. Two calls at once for a person who has no principal there yet can each
/// find none and each make one, and from then on this and [`principal`] refuse the person in that
/// project. No command of fwd mends it: a retired principal still carries its sign-in, and nothing
/// changes an `auth_subject`. A project made for a person has their principal from the first
/// ([`ProjectGraph::create_owned`]), so the two calls find that one. For a project that has none yet, whoever
/// makes the principal lets no other client ask for it before it is there.
pub async fn ensure_principal(
    graph: &ProjectGraph,
    auth_subject: &str,
    handle: &str,
    display_name: &str,
) -> Result<PrincipalView> {
    if let Some(found) = principal(graph, auth_subject).await? {
        return Ok(found);
    }
    let trx = graph.begin();
    let id = trx.create(&new_principal(graph.project(), auth_subject, handle, display_name)).await?.id();
    trx.commit().await?;
    Ok(graph.get(id).await?)
}

/// The person `auth_subject` names as a new principal of `project`: active, with no role, and not yet
/// belonging to the project.
pub(crate) fn new_principal(project: Ref<Project>, auth_subject: &str, handle: &str, display_name: &str) -> Principal {
    Principal {
        project,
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
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::durable;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah::property::{PropertyAccessError, PropertyError};
    use ankurah::{Context, Value};
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use std::collections::BTreeSet;
    use uuid::Uuid;

    /// Ada's person record on the server, by its id.
    const ADA: &str = "ada's record";

    #[test]
    fn a_handle_is_the_emails_local_part_in_the_characters_a_handle_takes() {
        assert_eq!(handle("Ada.Lovelace@example.com"), "ada-lovelace");
        assert_eq!(handle("ada+fwd@example.com"), "ada-fwd");
        assert_eq!(handle("\"a@b\"@example.com"), "-a-b-", "the local part ends at the last @");
        assert_eq!(handle("Åsa@example.com"), "-sa");
        assert_eq!(handle("no-address"), "no-address");
        for nothing in ["@example.com", ""] {
            assert_eq!(handle(nothing), "person", "{nothing:?}");
        }
    }

    /// The first client a person comes in by makes their principal, and every later one finds it, whatever
    /// handle and name that client gives. A person of the same handle whom another sign-in names is
    /// someone else, and so is the command line's, who carries none.
    #[tokio::test]
    async fn a_signed_in_person_is_made_once_and_found_again() -> Result<()> {
        let graph = project().await?;
        ops::ensure_principal(&graph, "ada", "Ada", PrincipalKind::Human, None).await?;
        assert!(principal(&graph, ADA).await?.is_none(), "no one signed in yet");

        let made = ensure_principal(&graph, ADA, "ada", "Ada Lovelace").await?;
        assert_eq!(made.kind()?, PrincipalKind::Human);
        assert_eq!((made.handle()?, made.display_name()?), ("ada".into(), "Ada Lovelace".into()));
        assert_eq!(made.auth_subject()?.as_deref(), Some(ADA));
        assert_eq!((made.active()?, made.member()?, made.agent_role()?), (true, Some(false), None));

        let other = ensure_principal(&graph, "another record", "ada", "Ada Byron").await?;
        assert_ne!(other.id(), made.id());
        let again = ensure_principal(&graph, ADA, "ada-l", "A. Lovelace").await?;
        assert_eq!((again.id(), again.handle()?), (made.id(), "ada".into()));
        assert_eq!(principal(&graph, ADA).await?.map(|p| p.id()), Some(made.id()));
        assert_eq!(ops::principals(&graph).await?.len(), 3);
        Ok(())
    }

    /// A person of two projects is a principal in each, and neither project finds the other's.
    #[tokio::test]
    async fn a_signed_in_person_is_another_principal_in_each_project() -> Result<()> {
        let ctx = context().await?;
        let here = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "here").await?;
        let there = ProjectGraph::ensure(ctx, Uuid::new_v4(), "there").await?;
        let made = ensure_principal(&here, ADA, "ada", "Ada").await?;
        assert!(principal(&there, ADA).await?.is_none());
        assert_ne!(ensure_principal(&there, ADA, "ada", "Ada").await?.id(), made.id());
        assert_eq!(principal(&here, ADA).await?.map(|p| p.id()), Some(made.id()));
        Ok(())
    }

    /// Two people who carry one sign-in are refused, to be found and to be made, since which of them the
    /// person acts as is not known.
    #[tokio::test]
    async fn two_people_with_one_sign_in_are_refused() -> Result<()> {
        let graph = project().await?;
        let mut both = BTreeSet::new();
        for handle in ["ada", "ada-l"] {
            both.insert(carrying_adas_sign_in(&graph, handle, PrincipalKind::Human).await?);
        }
        let found = principal(&graph, ADA).await.map(|_| ()).expect_err("two people carry it");
        let made = ensure_principal(&graph, ADA, "ada", "Ada").await.map(|_| ()).expect_err("two people carry it");
        for refused in [found, made] {
            let SeveralPeople { principals } = refused.downcast()?;
            assert_eq!(principals.len(), 2);
            assert_eq!(BTreeSet::from_iter(principals), both);
        }
        assert_eq!(ops::principals(&graph).await?.len(), 2, "no third is made");
        Ok(())
    }

    /// A principal whose sign-in is stored as something that is no text may be the person, so the project
    /// refuses the person, to be found and to be made, and is never taken for one they are not in yet.
    #[tokio::test]
    async fn a_project_with_a_sign_in_that_cannot_be_read_refuses_the_person() -> Result<()> {
        let graph = project().await?;
        let odd = ops::ensure_principal(&graph, "ada", "Ada", PrincipalKind::Human, None).await?;
        let trx = graph.begin();
        let sign_in = trx.edit(&graph.get::<PrincipalView>(odd).await?)?.auth_subject()?;
        sign_in.backend.set(sign_in.property, Some(Value::Bool(true)));
        trx.commit().await?;

        let found = principal(&graph, ADA).await.map(|_| ()).expect_err("it cannot be read");
        let made = ensure_principal(&graph, ADA, "ada", "Ada").await.map(|_| ()).expect_err("it cannot be read");
        for refused in [found, made] {
            let unread = refused.downcast::<PropertyAccessError>()?;
            let PropertyAccessError::Property(PropertyError::InvalidVariant { given, .. }) = &unread else {
                panic!("{unread:?}")
            };
            assert_eq!(given, &Value::Bool(true));
        }
        assert_eq!(ops::principals(&graph).await?.len(), 1, "no other is made");
        Ok(())
    }

    #[tokio::test]
    async fn an_agent_that_carries_a_persons_sign_in_is_not_the_person() -> Result<()> {
        let graph = project().await?;
        let agent = carrying_adas_sign_in(&graph, "builder", PrincipalKind::Agent).await?;
        assert!(principal(&graph, ADA).await?.is_none());
        assert_ne!(ensure_principal(&graph, ADA, "ada", "Ada").await?.id(), agent);
        Ok(())
    }

    /// A context on a node over a store in memory.
    async fn context() -> Result<Context> {
        let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        Ok(node.context_async(DEFAULT_CONTEXT).await?)
    }

    /// The graph of a project alone in a store in memory.
    async fn project() -> Result<ProjectGraph> {
        Ok(ProjectGraph::ensure(context().await?, Uuid::new_v4(), "signed in").await?)
    }

    /// A principal of `kind` named `handle` that carries Ada's sign-in, given it once it was made.
    async fn carrying_adas_sign_in(graph: &ProjectGraph, handle: &str, kind: PrincipalKind) -> Result<EntityId> {
        let id = ops::ensure_principal(graph, handle, handle, kind, None).await?;
        let trx = graph.begin();
        trx.edit(&graph.get::<PrincipalView>(id).await?)?.auth_subject()?.set(&Some(ADA.to_string()))?;
        trx.commit().await?;
        Ok(id)
    }
}
