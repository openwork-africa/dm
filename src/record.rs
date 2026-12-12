//! Turns said somewhere else, added to a conversation's history without running the model. When another harness answers
//! a person for an agent, the turns are recorded here, so this history is the only one: its assistant replies count
//! towards the first meeting, and the turns are compacted and summarised like any others.

use crate::{
    day,
    store::{
        messages::{ASSISTANT, USER},
        Store,
    },
    who::Who,
};
use anyhow::{bail, Context, Result};
use chrono_tz::Tz;
use serde::Deserialize;

/// What `dm record` reads on stdin.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    /// Oldest first.
    pub turns: Vec<Turn>,
    /// `<provider>/<model-id>` the day's summary uses should this record close the day before; the default model when left out.
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// `user` or `assistant`.
    pub role: String,
    pub content: String,
    /// When it was said, RFC 3339; now when left out.
    #[serde(default)]
    pub at: Option<String>,
}

impl Record {
    pub fn parse(json: &str) -> Result<Self> {
        serde_json::from_str(json).context("the record is not valid JSON of the right shape")
    }
}

/// Adds the turns to `who`'s day as `respond` adds its own: the day is moved to (closing the one before), each turn is
/// stored, and compaction is queued after a reply. Nothing is stored unless every turn is valid. Returns how many turns.
pub fn record(store: &Store, who: &Who, zone: Tz, record: &Record) -> Result<usize> {
    let mut rows = vec![];
    for turn in &record.turns {
        if turn.role != USER && turn.role != ASSISTANT {
            bail!(
                "a turn's role is `user` or `assistant`, not `{}`",
                turn.role
            );
        }
        let content = turn.content.trim();
        if content.is_empty() {
            bail!("a turn has no content");
        }
        let at = match &turn.at {
            Some(at) => chrono::DateTime::parse_from_rfc3339(at)
                .with_context(|| format!("`{at}` is not an RFC 3339 time"))?
                .with_timezone(&chrono::Utc),
            None => chrono::Utc::now(),
        }
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        rows.push((turn.role.as_str(), content, at));
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let model = record.model.as_deref().unwrap_or_default();
    let today = day::Moment::new(zone).day;
    if let Some(yesterday) = store.move_to_day(who, &today)? {
        store.close_day(who, &yesterday, model)?;
    }
    for (role, content, at) in &rows {
        store.add_message_at(who, &today, role, content, at)?;
    }
    if rows.iter().any(|(role, ..)| *role == ASSISTANT) {
        store.after_message(who, &today, model)?;
    }
    Ok(rows.len())
}
