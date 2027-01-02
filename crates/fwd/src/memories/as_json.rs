//! A memory, its attachments and its touches as JSON (docs/design/cli.md, "Memories"): each principal by
//! its id with its name beside it.

use super::print::Printer;
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::memories::{self, PlacedMemory, Standing};
use fwd_core::model::RelationView;
use fwd_core::ops;
use fwd_core::project_graph::Whose;
use serde_json::{json, Value};

/// A touch: by whom, `handle` being their name, when, what for, the scope its writer worked in, and the
/// work its words name.
pub(super) fn touch(r: &RelationView, handle: &str) -> Result<Value> {
    let bears_on = memories::bears_on(r)?;
    let via: Value = r.via()?.into();
    Ok(json!({
        "by": r.to_id()?.to_base64(),
        "by_handle": handle,
        "at": r.created()?,
        "for": r.note()?,
        "scope": via[ops::WRITTEN_IN_KEY],
        "bears_on": bears_on.iter().map(EntityId::to_base64).collect::<Vec<_>>(),
    }))
}

impl Printer<'_> {
    /// A memory: its texts, who wrote it down and when, how it ended where it did, whether it is attached
    /// to the reader, to whom it is attached and from whom it was detached, the last first, as far as
    /// `standing` was read, and its project when that is another.
    pub(super) async fn memory_json(
        &self,
        (placement, (_, title, why, description, created)): &PlacedMemory,
        project: &Whose,
        standing: &Standing,
    ) -> Result<Value> {
        let writer = created.by()?.id()?;
        let mut v = json!({
            "id": placement.id().to_base64(),
            "kind": "memory",
            "title": title.title()?,
            "why": ops::text(why.reason())?,
            "description": ops::text(description.description())?,
            "status": standing.ended.as_ref().map_or("open", |(outcome, _)| (*outcome).into()),
            "created_by": writer.to_base64(),
            "created_by_handle": self.handle(writer).await?,
            "created": created.created()?.unix_millis(),
            "attached_to_you": self.attached_to_reader(&standing.attached)?,
            "attached_to": self.attachments_json(&standing.attached).await?,
        });
        if let Some((_, closed)) = &standing.ended {
            v["closed"] = json!(closed.closed()?.map(|at| at.unix_millis()));
            v["closed_reason"] = json!(closed.reason()?);
            if let Some(by) = closed.by()? {
                v["closed_by"] = json!(by.id()?.to_base64());
                v["closed_by_handle"] = json!(self.handle(by.id()?).await?);
            }
        }
        // Left out where there is none, since a list of what is attached reads none.
        if !standing.detached.is_empty() {
            v["detached_from"] = self.attachments_json(standing.detached.iter().rev()).await?;
        }
        if let Whose::Other(p) = project {
            v["project"] = json!(p.name);
        }
        Ok(v)
    }

    async fn attachments_json<'r>(&self, attachments: impl IntoIterator<Item = &'r RelationView>) -> Result<Value> {
        let mut listed = Vec::new();
        for r in attachments {
            listed.push(self.attachment_json(r).await?);
        }
        Ok(Value::Array(listed))
    }

    /// An attachment: to whom, since when, when the memory was last used in their session where it was,
    /// and once it ended, when, by whom and why.
    async fn attachment_json(&self, r: &RelationView) -> Result<Value> {
        let principal = r.to_id()?;
        let mut v = json!({
            "id": principal.to_base64(),
            "handle": self.handle(principal).await?,
            "since": r.created()?,
        });
        if let Some(at) = r.last_used()? {
            v["last_used"] = json!(at);
        }
        if let Some(until) = r.closed()? {
            v["until"] = json!(until);
            v["reason"] = json!(r.closed_reason()?);
            if let Some(by) = r.closed_by()?.map(|by| by.id()).transpose()? {
                v["detached_by"] = json!(by.to_base64());
                v["detached_by_handle"] = json!(self.handle(by).await?);
            }
        }
        Ok(v)
    }
}
