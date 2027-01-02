//! The person who signed in to a hosted endpoint, and what a call works in that their assistant
//! ([`super::assistant`]) makes for them: read through the person's own context on the hosted node, so that
//! the node's policy, not the endpoint, decides which records are reached.

use super::{Hosting, KeptSearchIndex};
use ankurah::Context;
use anyhow::Result;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use uuid::Uuid;

/// A person signed in to a hosted endpoint, as the token the endpoint checked names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// The id of the person's record on the hosted node.
    pub id: String,
    pub email: String,
    /// What the person is called, when their sign-in said.
    pub name: Option<String>,
}

/// The projects one call made for a signed-in person works in: those the person's context reads on the
/// hosted node, which its policy keeps to the projects the person owns, each by its graph over that
/// context. A hosted endpoint's [`Admission`](super::Admission) makes one for each call, from the
/// token that call carries, so that nothing one call reads through is reachable from another's.
pub struct PersonHosting {
    paths: Paths,
    page: String,
    projects: Vec<(NamedProject, ProjectGraph)>,
}

impl PersonHosting {
    /// The projects that `ctx` reads, a context on the hosted node that acts as the person alone;
    /// `paths` are the server's own folders, whose runtime folder holds the node's move lock
    /// (`task_move::MoveLock`), and `page` is the address of the web app where the person sees their
    /// projects.
    pub async fn open(ctx: Context, paths: Paths, page: String) -> Result<PersonHosting> {
        // Every project's record is read once to make a graph and once more for its UUID and name,
        // since fwd-core lists the records only through a graph it already has.
        let projects = match NodeGraph::new(ctx).projects().await?.first() {
            Some(any) => any
                .projects()
                .await?
                .into_iter()
                .map(|record| {
                    let graph = any.graph_of_project(&record);
                    (NamedProject { id: record.uuid, name: record.name }, graph)
                })
                .collect(),
            None => Vec::new(),
        };
        Ok(PersonHosting { paths, page, projects })
    }
}

impl Hosting for PersonHosting {
    fn paths(&self) -> &Paths {
        &self.paths
    }

    fn page(&self) -> String {
        self.page.clone()
    }

    fn projects(&self) -> Vec<(Uuid, String, Option<String>)> {
        let mut list: Vec<(Uuid, String, Option<String>)> =
            self.projects.iter().map(|(project, _)| (project.id, project.name.clone(), None)).collect();
        list.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        list
    }

    fn open(&self, id: Uuid) -> Option<(NamedProject, ProjectGraph)> {
        self.projects.iter().find(|(project, _)| project.id == id).cloned()
    }

    /// A search index holds the records of every project of its node, and what a person may reach is the policy's to
    /// decide, which no search asks. So none is kept here.
    fn search_index(&self) -> Option<KeptSearchIndex> {
        None
    }
}
