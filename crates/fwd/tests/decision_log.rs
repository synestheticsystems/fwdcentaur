//! The log of decisions as `fwd decision export` prints it, a file a project keeps, so that the same
//! records make the same file each time. What an entry says of a decision is tested beside it
//! (`fwd_core::decision_log`). The test runs the CLI against a scratch daemon of its own.

#[path = "common/checkout.rs"]
mod checkout;

use ankurah::EntityId;
use anyhow::{anyhow, Result};
use checkout::Checkout;

/// What a decision was decided in is listed as it was cited, and by the citations' ids where they were
/// made at one moment, as those a decision is filed with are.
#[test]
fn what_a_decision_was_decided_in_is_listed_in_one_order_each_time() -> Result<()> {
    let s = Checkout::new("log")?;
    let mut create = vec!["decision".to_string(), "create".into(), "Retries back off".into()];
    for title in ["Bill", "Cap", "Double", "Jitter", "Log", "Name"] {
        create.extend(["--from".to_string(), s.made(&["task", "create", title])?]);
    }
    let create: Vec<&str> = create.iter().map(String::as_str).collect();
    // Filed again until the citations' ids come in another order than the ids' texts, by which the
    // daemon's store happens to hand records out: a log that left the tie to the store would show it.
    loop {
        let decision = s.made(&create)?;
        let printed = s.json(&["relations", &decision])?;
        let cites = printed.as_array().ok_or_else(|| anyhow!("no relations in {printed}"))?.iter();
        let mut cites: Vec<(EntityId, String)> = cites
            .map(|r| {
                Ok((
                    r["id"].as_str().unwrap_or_default().parse()?,
                    r["other"]["name"].as_str().unwrap_or_default().to_string(),
                ))
            })
            .collect::<Result<_>>()?;
        cites.sort();
        let named: Vec<String> = cites.iter().map(|(_, title)| format!("task “{}”", title)).collect();
        let log = s.text(&["decision", "export"])?;
        let last = log.rsplit("Decided in ").next().unwrap_or_default();
        assert!(last.starts_with(&format!("{}.", named.join("; "))), "{named:?}: {log}");
        if !cites.is_sorted_by_key(|(id, _)| id.to_base64()) {
            return Ok(());
        }
    }
}
