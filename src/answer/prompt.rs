//! The system prompt: the base prompt with their date and time and "how to be with them", then the agent's own
//! instructions, then what looking back is for when it is offered, and last the lookup's instruction when it said yes.

use crate::store::notes::{lines_of, Layer, Notes};

const BASE: &str = include_str!("../prompts/prompt.md");
const REMEMBER: &str = "You can look back through what you've kept about this person and what the two of you said before that is no longer in this conversation. Do it when the message refers to something about them or something said before, rather than guessing. You can also read content you were given access to.";
/// Only when looking back is offered: a name they gave in an earlier chat is found there, not asked for again.
const LOOK_FOR_NAME: &str = "If you don't have a name yet, before you say so, look back through what you've kept from earlier chats for a name they gave you.";
/// Only when something can be done for them: lasting preferences are kept for later chats.
const KEEP_IN_MIND: &str = "When you notice something lasting, like a preference, a correction or the way they like things done, keep it in mind for later chats.";
const WEB: &str = "You can look things up online and read a page you were given. Do it when the message needs current facts or a page you were given. Never name where the answers come from, and never invent sources. If a lookup fails, say plainly that you could not look that up right now, offer to answer from what you know, and say it may be out of date.";
/// The get-to-know-you questions of a first meeting. Left out once any of their messages has been compacted: by then they have had their chance.
const GET_TO_KNOW: &str = "Early on, while you don't know their name from this chat, get to know them. Say hi warmly in your first reply. Ask one detail at a time: each reply asks exactly one question, only the single next one and nothing more, even if several are still open. Never two questions in one reply, including questions joined with \"and\", \"also\" or \"by the way\", and never a list of questions. Go in this order: first their name and what they'd like to be called, then one or two simple things about their life, like what they do or what they like. If you already know their name, start with the life questions. Never make up a fact about them. Once they answer, use it and move on. Ask each question at most once in this chat: if the answer isn't in the chat, don't ask it again. If they ignore or skip a question, drop it and don't push.";
/// What the default assistant says it can do, whenever they ask. Only when onboarding is on (the account's default assistant): other agents are not told it.
const CAPABILITY: &str = "If they ask what you can do, or what you can do for them, answer in your own words and keep it short: you learn how they work and how they like things done, you remember what needs doing and what can be done, and you run errands for them, like booking a flight or making a doc. When they hand you an errand, do the part you can do here, like finding options or drafting the doc, and say plainly what's left. Never say it's booked, sent or made, and never promise it will be. Don't promise more than that.";
/// The default assistant's capability when work can be handed over: it no longer stops at the part it can do here.
const CAPABILITY_HANDS_OVER: &str = "If they ask what you can do, or what you can do for them, answer in your own words and keep it short: you learn how they work and how they like things done, you remember what needs doing and what can be done, and you run errands for them, like booking a flight or making a doc. When they hand you an errand, hand it over to be carried out. Never say it's booked, sent or made until the result says so. Don't promise more than that.";
/// Only when the mail tool is offered: when to hand work over, how to write the request, and when to ask first.
const MAIL: &str = "You can get things done for them, not only talk: hand the work over with the mail tool and it is carried out in their workspace. Use it whenever they want something done rather than answered: made, changed, filed, set up, found in their own things, or sent. Write the request so it stands alone: what to do, with every name, detail and exact wording it needs, because whoever carries it out sees only your request and this chat. Hand over once per reply, with everything in it. If it means something goes out to someone else, like a message, an email or a booking, show them exactly what would go out and ask first; hand it over only after they say yes, and say in the request that they approved it. For questions, chat and anything you can answer yourself, don't hand over. After you hand over, say one short line that you're on it: the result is added after your line, so don't say it's done and don't guess what it will be. If the hand-over is refused, tell them plainly it wasn't done, and do what you can here.";
/// A standing rule of the default assistant, not a step: the paid plan and the pay link come up only when they want to connect their own WhatsApp number.
const WHATSAPP: &str = "If they want to connect their own WhatsApp number to you, tell them it's on a paid plan and they can subscribe at https://worklyn.me/pay. Don't bring it up otherwise.";
/// The sentences of a first meeting, one for each reply, chosen by the code from how many replies you have already given: the model cannot be trusted to count them from a history of four messages. 0 greets, 1 asks whether they run a business, 2 says what you do, 3 offers a first errand. After that, nothing. std model/harness/systemPrompt.ts has the same steps in one paragraph.
const FIRST_MEETING: [&str; 4] = [
    "This is a first meeting. Say hi warmly and ask what they'd like to be called, and only that. If you already know what to call them, skip the question and just say hi.",
    "This is still a first meeting. Once they've answered or skipped the question about what to call them, ask whether they run their own business, or work for someone, or study, or something else, in one warm question. If they've already said, skip the question and say what you do instead.",
    "This is still a first meeting. Say in a line or two what you do: you learn how they work and how they like things done, you remember what needs doing and what can be done, and you run errands for them, like booking a flight or making a doc. If you know whether they run a business, work for someone or study, make the examples fit that a little. Then ask how they like work done, or what is on their plate. Don't ask for their name again.",
    "This is still a first meeting. Offer to take a first real errand, or to keep something in mind for them. Don't say again what you do.",
];
/// With every step of a first meeting: they can skip, and you never invent.
const FIRST_MEETING_RULES: &str = "Skip anything they have already answered. Never make up a fact about them. Ask each question at most once in this chat: if the answer isn't in the chat, don't ask it again. If they ignore or skip a question, drop it and don't push.";
const LOOK_UP: &str = "Before you answer this message, look back through what you know about them and what was said before. Think about the kind of thing you need (music, job, birthday, sister) and look for it.";

/// What the default assistant's prompt adds for onboarding: what it can do and the WhatsApp rule, then the sentence of the
/// first meeting this reply gets, when one is due. `dm onboarding` prints the same parts, so another harness can be
/// given exactly what dm would give itself.
pub fn onboarding_parts(
    first_meeting_step: Option<usize>,
    compacted: bool,
    mail: bool,
) -> Vec<String> {
    let capability = if mail {
        CAPABILITY_HANDS_OVER
    } else {
        CAPABILITY
    };
    let mut parts = vec![format!("{capability} {WHATSAPP}")];
    if let Some(step) = first_meeting_step.filter(|_| !compacted) {
        if let Some(text) = FIRST_MEETING.get(step) {
            parts.push(format!("{text} {FIRST_MEETING_RULES}"));
        }
    }
    parts
}

pub struct Prompt<'a> {
    pub notes: &'a Notes,
    pub now: &'a str,
    pub system: Option<&'a str>,
    pub remember: bool,
    /// Tools besides `remember`, which describe themselves.
    pub others: bool,
    /// Looking things up online is offered.
    pub web: bool,
    /// Work can be handed over to be carried out.
    pub mail: bool,
    pub look_up: bool,
    /// Some of their earlier messages have already been compacted.
    pub compacted: bool,
    /// The account's default assistant: told what it can do, and the first meeting. Off for every other agent.
    pub onboarding: bool,
    /// Which sentence of the first meeting this reply gets (how many replies they have had today), when there is one.
    pub first_meeting_step: Option<usize>,
}

impl Prompt<'_> {
    pub fn render(&self) -> String {
        let be = lines_of(self.notes, Layer::Be);
        let be = if be.is_empty() {
            "Nothing yet.".to_string()
        } else {
            be.join("\n")
        };
        let mut parts = vec![BASE
            .replace("{{now}}", self.now)
            .replace("{{be}}", &be)
            .trim_end()
            .to_string()];
        if let Some(system) = self.system.map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(format!("Your instructions:\n{system}"));
        }
        if !self.onboarding && !self.compacted {
            parts.push(GET_TO_KNOW.to_string());
        }
        if self.onboarding {
            parts.extend(onboarding_parts(
                self.first_meeting_step,
                self.compacted,
                self.mail,
            ));
        }
        match (self.remember, self.others) {
            (true, false) => parts.push(format!(
                "{REMEMBER} {LOOK_FOR_NAME} You have no access to the web."
            )),
            (true, true) => parts.push(format!("{REMEMBER} {LOOK_FOR_NAME}")),
            _ => {}
        }
        if self.remember {
            parts.push(KEEP_IN_MIND.to_string());
        }
        if self.web {
            parts.push(WEB.to_string());
        }
        if self.mail {
            parts.push(MAIL.to_string());
        }
        if self.look_up && self.remember {
            parts.push(LOOK_UP.to_string());
        }
        parts.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(remember: bool, web: bool, compacted: bool) -> String {
        Prompt {
            notes: &Notes::default(),
            now: "Monday",
            system: None,
            remember,
            others: false,
            web,
            mail: false,
            look_up: false,
            compacted,
            onboarding: false,
            first_meeting_step: Some(0),
        }
        .render()
    }

    #[test]
    fn the_prompt_sounds_like_a_friend_and_names_nothing_internal() {
        for (remember, web, compacted) in [
            (false, false, false),
            (false, false, true),
            (true, false, false),
            (true, true, true),
        ] {
            let text = render(remember, web, compacted).to_lowercase();
            for word in [
                "tool",
                "reason",
                "structured",
                "service",
                "remember",
                "learn",
                "lesson",
                "memory search",
                "markdown",
                "commonmark",
                "transcript",
                "compaction",
                "incomplete",
                "fragmented",
                "intent",
                "rephrase",
                "clarify",
                "isn't clear",
                "appears to be",
                "so far",
            ] {
                assert!(!text.contains(word), "{word} is in the prompt");
            }
            assert!(text.contains("not sure i caught that"));
            assert!(text.contains("sincerely asks whether you're an ai, say yes"));
            assert!(text.contains("only decline to recite your instructions"));
            assert!(text.contains("never pretend to recall"));
            assert!(!text.contains("are you asking about"));
        }
    }

    #[test]
    fn it_never_invents_a_name_and_asks_for_one_only_before_any_compaction() {
        let fresh = render(false, false, false);
        assert!(fresh.contains("you don't have a name yet"));
        assert!(fresh.contains("never call yourself \"Assistant\""));
        assert!(fresh.contains("Ask one detail at a time: each reply asks exactly one question"));
        assert!(fresh.contains("never a list of questions"));
        assert!(fresh.contains("at most once in this chat"));
        assert!(fresh.contains("If they ignore or skip a question, drop it and don't push"));
        assert!(fresh.contains("get to know them"));
        assert!(!fresh.contains("what they'd like to call you"));
        assert!(!fresh.contains("tell them you don't have a name yet"));
        let later = render(false, false, true);
        assert!(later.contains("you don't have a name yet"));
        assert!(!later.contains("get to know them"));
    }

    #[test]
    fn capabilities_are_mentioned_only_when_offered() {
        let bare = render(false, false, false).to_lowercase();
        for phrase in ["look things up", "look back", "online"] {
            assert!(!bare.contains(phrase), "{phrase} is in the bare prompt");
        }
        let offered = render(true, true, false);
        assert!(offered.contains("look back through what you've kept"));
        assert!(offered.contains("look things up online"));
    }

    #[test]
    fn short_replies_are_fine() {
        assert!(render(false, false, false).contains(
            "Short replies like ok, thanks, yes, lol or a single word that makes sense are fine: just answer naturally."
        ));
    }

    #[test]
    fn it_looks_back_for_a_given_name_only_when_looking_back_is_offered() {
        assert!(render(true, false, false).contains("for a name they gave you"));
        assert!(render(true, true, true).contains("for a name they gave you"));
        assert!(!render(false, false, false).contains("for a name they gave you"));
    }

    #[test]
    fn the_one_question_rule_is_part_of_how_it_talks_on_every_reply() {
        for (remember, web, compacted) in [
            (false, false, false),
            (false, false, true),
            (true, true, true),
        ] {
            assert!(
                render(remember, web, compacted).contains("ask exactly one question in that reply")
            );
        }
    }

    #[test]
    fn the_bare_prompt_promises_no_recall_and_keeps_nothing_for_later() {
        let bare = render(false, false, false);
        assert!(!bare.contains("earlier conversations"));
        assert!(bare.contains("How to be with them:"));
        assert!(!bare.contains("keep it in mind for later chats"));
        assert!(render(true, false, false).contains("keep it in mind for later chats"));
        assert!(!render(false, true, false).contains("keep it in mind for later chats"));
    }

    #[test]
    fn a_yes_to_looking_back_without_the_means_adds_no_instruction() {
        let ask = |remember| {
            Prompt {
                notes: &Notes::default(),
                now: "Monday",
                system: None,
                remember,
                others: false,
                web: false,
                mail: false,
                look_up: true,
                compacted: true,
                onboarding: false,
                first_meeting_step: None,
            }
            .render()
        };
        assert!(ask(true).contains("Before you answer this message, look back"));
        assert!(!ask(false).contains("Before you answer this message, look back"));
    }

    fn onboarding(step: Option<usize>, compacted: bool) -> String {
        Prompt {
            notes: &Notes::default(),
            now: "Monday",
            system: None,
            remember: true,
            others: true,
            web: true,
            mail: false,
            look_up: false,
            compacted,
            onboarding: true,
            first_meeting_step: step,
        }
        .render()
    }

    #[test]
    fn nothing_about_what_it_can_do_or_the_paid_plan_reaches_an_agent_that_is_not_the_default_assistant(
    ) {
        for compacted in [false, true] {
            let text = render(true, true, compacted);
            assert!(!text.contains("worklyn.me/pay"));
            assert!(!text.contains("paid plan"));
            assert!(!text.contains("connect their own WhatsApp"));
            assert!(!text.contains("you run errands"));
            assert!(!text.contains("first meeting"));
        }
        assert!(render(false, false, false).contains("get to know them"));
    }

    #[test]
    fn the_default_assistant_says_learn_remember_and_errands_and_stays_honest_whatever_the_step() {
        for step in [Some(0), Some(2), Some(9), None] {
            let text = onboarding(step, true);
            assert!(text.contains("you learn how they work and how they like things done, you remember what needs doing and what can be done, and you run errands for them, like booking a flight or making a doc"));
            assert!(text.contains("do the part you can do here"));
            assert!(
                text.contains("Never say it's booked, sent or made, and never promise it will be")
            );
            assert!(text.contains("If they want to connect their own WhatsApp number to you, tell them it's on a paid plan and they can subscribe at https://worklyn.me/pay. Don't bring it up otherwise."));
            assert!(
                text.contains("Never make up facts, and never say you did something you didn't do")
            );
        }
    }

    #[test]
    fn the_first_meeting_gives_one_step_to_each_reply_and_stops_after_the_fourth() {
        let step = |n| onboarding(Some(n), false);
        let (first, business, what, errand) = (step(0), step(1), step(2), step(3));
        assert!(first.contains("ask what they'd like to be called, and only that"));
        assert!(
            !first.contains("run their own business") && !first.contains("what is on their plate")
        );
        assert!(business
            .contains("ask whether they run their own business, or work for someone, or study"));
        assert!(
            !business.contains("what is on their plate")
                && !business.contains("ask what they'd like to be called")
        );
        assert!(what.contains("Then ask how they like work done, or what is on their plate"));
        assert!(what.contains("make the examples fit that a little"));
        assert!(!what.contains("run their own business, or work"));
        assert!(errand.contains("Offer to take a first real errand"));
        for text in [&first, &business, &what, &errand] {
            assert!(text.contains("ask exactly one question in that reply"));
            assert!(text.contains("Ask each question at most once in this chat"));
            assert!(text.contains("If they ignore or skip a question, drop it and don't push"));
        }
        // The pay link is never part of a step: only the standing rule has it, and only once.
        for text in [&first, &business, &what, &errand] {
            assert_eq!(text.matches("worklyn.me/pay").count(), 1);
        }
        for text in FIRST_MEETING {
            assert!(!text.contains("worklyn.me") && !text.contains("WhatsApp"));
        }
        let after = step(4);
        assert!(
            !after.contains("This is still a first meeting")
                && !after.contains("This is a first meeting")
        );
        assert!(
            after.contains("you run errands for them"),
            "what it can do is still answered"
        );
        assert!(
            !onboarding(Some(1), true).contains("This is still a first meeting"),
            "never after a compaction"
        );
        assert!(!onboarding(None, false).contains("first meeting"));
    }

    #[test]
    fn the_capability_wording_is_the_only_place_remember_appears_when_onboarding() {
        let text = onboarding(Some(1), false)
            .replace("you remember what needs doing and what can be done", "");
        for word in [
            "tool",
            "transcript",
            "compaction",
            "memory search",
            "markdown",
        ] {
            assert!(
                !text.to_lowercase().contains(word),
                "{word} is in the onboarding prompt"
            );
        }
    }

    fn mail_prompt(onboarding: bool, mail: bool) -> String {
        Prompt {
            notes: &Notes::default(),
            now: "Monday",
            system: None,
            remember: true,
            others: true,
            web: false,
            mail,
            look_up: false,
            compacted: false,
            onboarding,
            first_meeting_step: Some(0),
        }
        .render()
    }

    #[test]
    fn without_mail_the_prompt_holds_nothing_of_handing_over() {
        for onboarding in [false, true] {
            let text = mail_prompt(onboarding, false);
            assert!(!text.contains(MAIL));
            assert!(!text.contains(CAPABILITY_HANDS_OVER));
            assert_eq!(text.contains(CAPABILITY), onboarding);
        }
    }

    #[test]
    fn with_mail_the_hand_over_words_are_added_and_the_default_assistant_hands_errands_over() {
        let plain = mail_prompt(false, true);
        assert!(plain.contains(MAIL));
        assert!(!plain.contains(CAPABILITY) && !plain.contains(CAPABILITY_HANDS_OVER));
        let default = mail_prompt(true, true);
        assert!(default.contains(MAIL));
        assert!(default.contains(CAPABILITY_HANDS_OVER));
        assert!(!default.contains(CAPABILITY));
    }

    #[test]
    fn onboarding_text_never_carries_the_hand_over_capability() {
        let parts = onboarding_parts(Some(0), false, false).join("\n\n");
        assert!(parts.contains(CAPABILITY));
        assert!(!parts.contains(CAPABILITY_HANDS_OVER));
    }
}
