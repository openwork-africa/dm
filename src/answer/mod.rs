//! Answering one message, start to end: the day, the history, the lookup, the answer streamed out, and what it used.
//! Compaction and summaries are only queued here (jobs.rs); they run once the answer is out.

mod lookup;
pub mod output;
mod prompt;
mod rounds;

use crate::{
    config::request::Request,
    day,
    memory::remember,
    provider::{
        chat::{Chat, Message, Reply, Usage},
        Model,
    },
    store::{
        messages::{StoredMessage, ASSISTANT, USER},
        Store,
    },
    tools::{self, Setup},
    who::Who,
};
use anyhow::{anyhow, Result};
use chrono_tz::Tz;
use output::{Line, Sink};
use prompt::Prompt;
use rounds::answer;

#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    pub reply: String,
    pub model: String,
    pub usage: Usage,
    pub cost_usd: f64,
}

/// Counts each call in the store and adds up what the answer used and cost.
struct Ledger<'a> {
    store: &'a Store,
    today: &'a str,
    who: &'a Who,
    total: Usage,
    cost: f64,
}

impl Ledger<'_> {
    fn count(&mut self, purpose: &str, model: &Model, usage: Usage) -> Result<()> {
        self.total.add(usage);
        self.cost += self
            .store
            .count_call(self.today, self.who, purpose, model, &usage)?;
        Ok(())
    }
}

/// The model that answers, and the one that decides on a lookup when the request asks for one and `remember` is a tool.
fn models(request: &Request, http: &reqwest::Client) -> Result<(Model, Option<Model>)> {
    let model = Model::new(
        http.clone(),
        request.providers.target(request.model.as_deref())?,
    )?;
    let decider = match request
        .lookup
        .as_ref()
        .filter(|_| request.tools().has(remember::NAME))
    {
        Some(lookup) => Some(Model::new(
            http.clone(),
            request
                .providers
                .target(lookup.model.as_deref().or(request.model.as_deref()))?,
        )?),
        None => None,
    };
    Ok((model, decider))
}

pub async fn respond(
    store: &Store,
    http: &reqwest::Client,
    request: &Request,
    out: &mut dyn Sink,
) -> Result<Answered> {
    let message = request
        .message
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| anyhow!("there is no message to answer"))?;
    let (model, decider) = models(request, http)?;
    let who = Who::new(request.agent(), request.person.as_deref())?;
    let zone = request
        .time_zone
        .as_deref()
        .map_or_else(|| day::zone(&day::system_zone()), day::zone)?;
    let day::Moment {
        day: today,
        display: now,
    } = day::Moment::new(zone);

    if let Some(yesterday) = store.move_to_day(&who, &today)? {
        store.close_day(&who, &yesterday, &model.label())?;
    }
    store.add_message(&who, &today, USER, message)?;
    // The model sees the newest four messages, grouped by speaker (see `messages_of`). Older ones are compacted.
    let mut all = store.history(&who, &today)?;
    // The replies they have already had today say which step of the first meeting this one is: the model only sees four messages.
    let first_meeting_step = Some(replies_in(&all));
    let history = {
        let start = all.len().saturating_sub(MODEL_HISTORY);
        all.split_off(start)
    };
    let last_reply = history
        .iter()
        .rev()
        .find(|m| m.role == ASSISTANT)
        .map(|m| m.content.clone());

    let mut ledger = Ledger {
        store,
        today: &today,
        who: &who,
        total: Usage::default(),
        cost: 0.0,
    };
    let look_up = match &decider {
        Some(decider) => {
            let decision = lookup::decide(decider, message, last_reply.as_deref(), &now).await;
            if let Some(usage) = decision.usage {
                ledger.count("lookup", decider, usage)?;
            }
            Some(decision.needed)
        }
        None => None,
    };
    let listed = request.tools();
    let offer_remember = listed.has(remember::NAME) && look_up != Some(false);
    let notes = store.notes(&who)?;
    let setup = Setup {
        store,
        who: &who,
        http,
    };
    let tools = tools::open(
        &listed,
        |name| name == remember::NAME && !offer_remember,
        &setup,
    )
    .await;
    let system = Prompt {
        notes: &notes,
        now: &now,
        system: request.system.as_deref(),
        remember: offer_remember,
        others: tools.len() > usize::from(offer_remember),
        web: tools.iter().any(|t| t.spec().name == "web_search"),
        mail: tools.iter().any(|t| t.spec().name == "mail" && t.usable()),
        look_up: look_up == Some(true) && offer_remember,
        compacted: is_compacted(store, &who, &today)?,
        onboarding: request.onboarding,
        first_meeting_step,
    }
    .render();

    let answer = answer(
        &model,
        Chat {
            system,
            messages: messages_of(history),
            tools: tools.iter().map(|t| t.spec().clone()).collect(),
        },
        &tools,
        out,
    )
    .await?;
    for usage in &answer.rounds {
        ledger.count("chat", &model, *usage)?;
    }
    if !answer.reply.trim().is_empty() {
        store.add_message(&who, &today, ASSISTANT, &answer.reply)?;
        store.after_message(&who, &today, &model.label())?;
    }
    let answered = Answered {
        reply: answer.reply,
        model: model.label(),
        usage: ledger.total,
        cost_usd: ledger.cost,
    };
    out.line(&Line::Done {
        reply: &answered.reply,
        model: &answered.model,
        usage: answered.usage,
        cost_usd: answered.cost_usd,
    });
    Ok(answered)
}

/// How many replies the history holds: the step of the first meeting the next reply is.
fn replies_in(history: &[StoredMessage]) -> usize {
    history.iter().filter(|m| m.role == ASSISTANT).count()
}

/// Whether the first meeting is behind them: some of their messages were compacted, or they were answered on an earlier day.
fn is_compacted(store: &Store, who: &Who, today: &str) -> Result<bool> {
    Ok(store.has_compacted(who)? || store.has_earlier_day(who, today)?)
}

/// What the default assistant's prompt adds for onboarding as the person's next reply stands, as `respond` would put it
/// (parts joined by a blank line), without running the model or writing anything.
pub fn onboarding_text(store: &Store, who: &Who, zone: Tz) -> Result<String> {
    let today = day::Moment::new(zone).day;
    let step = replies_in(&store.history(who, &today)?);
    let compacted = is_compacted(store, who, &today)?;
    Ok(prompt::onboarding_parts(Some(step), compacted, false).join("\n\n"))
}

/// How many of the newest messages of the day go to the model.
const MODEL_HISTORY: usize = 4;

/// The history as the model is sent it. A failed or empty answer leaves two user rows in a row, and some hosts reject
/// roles that do not alternate, so rows of one role are joined.
fn messages_of(history: Vec<StoredMessage>) -> Vec<Message> {
    let mut messages: Vec<Message> = vec![];
    for m in history {
        match (m.role == USER, messages.last_mut()) {
            (true, Some(Message::User(said))) => {
                said.push_str("\n\n");
                said.push_str(&m.content);
            }
            (false, Some(Message::Assistant(reply))) => {
                reply.text.push_str("\n\n");
                reply.text.push_str(&m.content);
            }
            (true, _) => messages.push(Message::User(m.content)),
            (false, _) => messages.push(Message::Assistant(Reply {
                text: m.content,
                ..Reply::default()
            })),
        }
    }
    messages
}
