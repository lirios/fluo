// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The requests waiting for an answer. The first one is shown, and the others
//! wait for their turn.

use std::collections::VecDeque;

use async_channel::{Receiver, Sender};

use crate::{Answer, DENIED, ENDED, Event, GRANTED, Request};

/// How many calls about requests that have not arrived yet are remembered
const EARLY_LIMIT: usize = 32;

/// Who asked: the caller's unique name, which a peer-to-peer connection does
/// not have, and the ID it gave
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Caller {
    pub(crate) name: Option<String>,
    pub(crate) id: u32,
}

/// What the user did with the request that is shown
pub(crate) enum Verdict<'a> {
    /// Allowed access, with a value for each of its choices, in their order
    Allow(&'a [String]),
    /// Picked an application, or the name of a launcher
    Choose(&'a str),
    /// Refused, or dismissed the dialog
    Refuse,
}

struct Pending {
    /// What the user interface calls it
    ticket: u32,
    caller: Caller,
    request: Request,
    reply: Sender<Answer>,
}

pub(crate) struct Queue {
    pending: VecDeque<Pending>,
    /// Closed before they arrived: calls are handled concurrently, so `Close`
    /// may get here first
    closed: VecDeque<Caller>,
    /// New choices for requests that have not arrived, for the same reason
    updates: VecDeque<(Caller, Vec<String>)>,
    last_ticket: u32,
    sink: Box<dyn Fn(Event) + Send>,
}

impl Queue {
    /// `sink` must not call back into the service
    pub(crate) fn new(sink: Box<dyn Fn(Event) + Send>) -> Self {
        Self {
            pending: VecDeque::new(),
            closed: VecDeque::new(),
            updates: VecDeque::new(),
            last_ticket: 0,
            sink,
        }
    }

    pub(crate) fn emit(&self, event: Event) {
        (self.sink)(event);
    }

    /// Where the answer of a new request arrives
    pub(crate) fn push(&mut self, caller: Caller, request: impl Into<Request>) -> Receiver<Answer> {
        let mut request = request.into();
        let (reply, answer) = async_channel::bounded(1);
        let update = self
            .updates
            .iter()
            .position(|(early, _)| *early == caller)
            .and_then(|index| self.updates.remove(index));
        if let Some(index) = self.closed.iter().position(|closed| *closed == caller) {
            self.closed.remove(index);
            let _ = reply.try_send((ENDED, Vec::new()));
            return answer;
        }
        match &mut request {
            Request::Launcher(_) => {}
            Request::Access(access) => {
                for choice in &mut access.choices {
                    choice.selected = choice.pick(None);
                }
            }
            Request::AppChooser(chooser) => {
                if let Some((_, choices)) = update {
                    chooser.choices = choices;
                }
            }
        }
        self.last_ticket = self.last_ticket.checked_add(1).unwrap_or(1);
        self.pending.push_back(Pending {
            ticket: self.last_ticket,
            caller,
            request,
            reply,
        });
        if self.pending.len() == 1 {
            self.show();
        }
        answer
    }

    /// The user answered the request that is shown; anything else is stale, as
    /// is a verdict that does not fit the request
    pub(crate) fn answer(&mut self, ticket: u32, verdict: Verdict<'_>) {
        let Some(pending) = self.pending.front() else {
            return;
        };
        if pending.ticket != ticket {
            return;
        }
        let answer = match (&pending.request, verdict) {
            (_, Verdict::Refuse) => (DENIED, Vec::new()),
            (Request::Access(access), Verdict::Allow(selected)) => {
                let values = access.choices.iter().enumerate().map(|(index, choice)| {
                    let value = selected.get(index).map(String::as_str);
                    (choice.id.clone(), choice.pick(value))
                });
                (GRANTED, values.collect())
            }
            (Request::AppChooser(chooser), Verdict::Choose(app_id)) => {
                if chooser.choices.iter().any(|choice| choice == app_id) {
                    (GRANTED, vec![("choice".to_owned(), app_id.to_owned())])
                } else {
                    // Taken away while the user picked it: the dialog is gone
                    // already, so the request cannot wait for another answer
                    (ENDED, Vec::new())
                }
            }
            (Request::Launcher(launcher), Verdict::Choose(name)) => {
                let name = match name.trim() {
                    name if launcher.editable_name && !name.is_empty() => name,
                    _ => &launcher.name,
                };
                (GRANTED, vec![("name".to_owned(), name.to_owned())])
            }
            _ => return,
        };
        if let Some(pending) = self.pending.pop_front() {
            let _ = pending.reply.try_send(answer);
        }
        self.show();
    }

    /// The caller offers other applications
    pub(crate) fn update(&mut self, caller: &Caller, choices: Vec<String>) {
        let shown = self.pending.front().map(|p| p.ticket);
        let Some(pending) = self.pending.iter_mut().find(|p| p.caller == *caller) else {
            self.updates.retain(|(early, _)| early != caller);
            remember(&mut self.updates, (caller.clone(), choices));
            return;
        };
        let Request::AppChooser(chooser) = &mut pending.request else {
            return;
        };
        chooser.choices = choices.clone();
        let ticket = pending.ticket;
        if shown == Some(ticket) {
            self.emit(Event::Choices { ticket, choices });
        }
    }

    /// The caller takes back a request
    pub(crate) fn close(&mut self, caller: &Caller) {
        if !self.end(|pending| pending.caller == *caller) {
            remember(&mut self.closed, caller.clone());
        }
    }

    /// The connection `name` is not the portal any more
    pub(crate) fn drop_caller(&mut self, name: &str) {
        let gone = |caller: &Caller| caller.name.as_deref() == Some(name);
        self.closed.retain(|caller| !gone(caller));
        self.updates.retain(|(caller, _)| !gone(caller));
        self.end(|pending| gone(&pending.caller));
    }

    /// Ends every request that `matches`, and says whether there was any
    fn end(&mut self, matches: impl Fn(&Pending) -> bool) -> bool {
        let shown = self.pending.front().map(|p| p.ticket);
        let count = self.pending.len();
        self.pending.retain(|pending| {
            let end = matches(pending);
            if end {
                let _ = pending.reply.try_send((ENDED, Vec::new()));
            }
            !end
        });
        if let Some(ticket) = shown
            && self.pending.front().map(|p| p.ticket) != Some(ticket)
        {
            self.emit(Event::Closed { ticket });
            self.show();
        }
        self.pending.len() != count
    }

    fn show(&self) {
        if let Some(pending) = self.pending.front() {
            let ticket = pending.ticket;
            self.emit(match pending.request.clone() {
                Request::Access(request) => Event::Access { ticket, request },
                Request::AppChooser(request) => Event::AppChooser { ticket, request },
                Request::Launcher(request) => Event::Launcher { ticket, request },
            });
        }
    }
}

/// Adds to what is remembered, forgetting the oldest when there is too much
fn remember<T>(remembered: &mut VecDeque<T>, item: T) {
    if remembered.len() == EARLY_LIMIT {
        remembered.pop_front();
    }
    remembered.push_back(item);
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::{AccessRequest, AppChooserRequest, Choice, LauncherRequest};

    fn queue() -> (Queue, mpsc::Receiver<Event>) {
        let (sender, events) = mpsc::channel();
        let sink = move |event| sender.send(event).unwrap();
        (Queue::new(Box::new(sink)), events)
    }

    fn caller(id: u32) -> Caller {
        Caller {
            name: Some(":1.1".into()),
            id,
        }
    }

    fn request(title: &str) -> AccessRequest {
        AccessRequest {
            title: title.into(),
            ..AccessRequest::default()
        }
    }

    /// The ticket and title of what is shown next
    fn shown(events: &mpsc::Receiver<Event>) -> (u32, String) {
        match events.try_recv().unwrap() {
            Event::Access { ticket, request } => (ticket, request.title),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn names_a_launcher_as_far_as_it_may_be_renamed() {
        let (mut queue, events) = queue();
        for (editable_name, typed, name) in [
            (true, " Mail ", "Mail"),
            (true, "  ", "Proposed"),
            (false, "Mail", "Proposed"),
        ] {
            let answer = queue.push(
                caller(1),
                LauncherRequest {
                    name: "Proposed".into(),
                    editable_name,
                    ..LauncherRequest::default()
                },
            );
            let Event::Launcher { ticket, .. } = events.try_recv().unwrap() else {
                panic!("not a launcher");
            };
            queue.answer(ticket, Verdict::Choose(typed));
            assert_eq!(
                answer.try_recv().unwrap(),
                (GRANTED, vec![("name".into(), name.into())])
            );
        }
    }

    #[test]
    fn shows_one_at_a_time() {
        let (mut queue, events) = queue();
        let first = queue.push(caller(1), request("first"));
        let second = queue.push(caller(2), request("second"));
        let (ticket, title) = shown(&events);
        assert_eq!(title, "first");
        assert!(events.try_recv().is_err());

        queue.answer(ticket, Verdict::Allow(&[]));
        assert_eq!(first.try_recv().unwrap(), (GRANTED, Vec::new()));
        let (next, title) = shown(&events);
        assert_eq!(title, "second");

        // A second answer for the first one does nothing to the second
        queue.answer(ticket, Verdict::Allow(&[]));
        assert!(second.try_recv().is_err());
        queue.answer(next, Verdict::Refuse);
        assert_eq!(second.try_recv().unwrap(), (DENIED, Vec::new()));
    }

    #[test]
    fn closing_takes_the_dialog_down() {
        let (mut queue, events) = queue();
        let first = queue.push(caller(1), request("first"));
        let second = queue.push(caller(2), request("second"));
        let third = queue.push(caller(3), request("third"));
        let (ticket, _) = shown(&events);

        // One that waits ends without a word to the user interface
        queue.close(&caller(2));
        assert_eq!(second.try_recv().unwrap(), (ENDED, Vec::new()));
        assert!(events.try_recv().is_err());

        queue.close(&caller(1));
        assert_eq!(first.try_recv().unwrap(), (ENDED, Vec::new()));
        assert_eq!(events.try_recv().unwrap(), Event::Closed { ticket });
        assert_eq!(shown(&events).1, "third");
        assert!(third.try_recv().is_err());
    }

    #[test]
    fn remembers_a_close_that_came_first() {
        let (mut queue, events) = queue();
        queue.close(&caller(1));
        let answer = queue.push(caller(1), request("late"));
        assert_eq!(answer.try_recv().unwrap(), (ENDED, Vec::new()));
        assert!(events.try_recv().is_err());
        for id in 0..2 * EARLY_LIMIT as u32 {
            queue.close(&caller(id));
        }
        assert_eq!(queue.closed.len(), EARLY_LIMIT);
    }

    #[test]
    fn ends_the_requests_of_a_caller_that_left() {
        let (mut queue, events) = queue();
        let gone = queue.push(caller(1), request("gone"));
        let other = Caller {
            name: Some(":1.2".into()),
            id: 1,
        };
        let stays = queue.push(other, request("stays"));
        let (ticket, _) = shown(&events);

        queue.drop_caller(":1.1");
        assert_eq!(gone.try_recv().unwrap(), (ENDED, Vec::new()));
        assert_eq!(events.try_recv().unwrap(), Event::Closed { ticket });
        assert_eq!(shown(&events).1, "stays");
        assert!(stays.try_recv().is_err());
    }

    #[test]
    fn answers_every_choice_with_a_value_it_has() {
        let options = vec![("a".to_owned(), "A".into()), ("b".to_owned(), "B".into())];
        let choice = |id: &str, options: &[(String, String)], selected: &str| Choice {
            id: id.into(),
            label: id.into(),
            options: options.to_vec(),
            selected: selected.into(),
        };
        let mut asked = request("choices");
        asked.choices = vec![
            choice("yes-no", &[], ""),
            choice("kept", &options, "b"),
            choice("picked", &options, ""),
            choice("wrong", &[], "true"),
        ];

        let (mut queue, events) = queue();
        let answer = queue.push(caller(1), asked);
        let Event::Access { ticket, request } = events.try_recv().unwrap() else {
            panic!("nothing is shown");
        };
        // The user interface gets a value to show for each
        let selected: Vec<&str> = request
            .choices
            .iter()
            .map(|c| c.selected.as_str())
            .collect();
        assert_eq!(selected, ["false", "b", "a", "true"]);

        let selected = ["true".into(), "".into(), "b".into(), "maybe".into()];
        queue.answer(ticket, Verdict::Allow(&selected));
        let (response, choices) = answer.try_recv().unwrap();
        assert_eq!(response, GRANTED);
        let expected = [
            ("yes-no", "true"),
            ("kept", "b"),
            ("picked", "b"),
            ("wrong", "true"),
        ];
        assert_eq!(
            choices,
            expected.map(|(id, value)| (id.to_owned(), value.to_owned()))
        );
    }

    fn chooser(choices: &[&str]) -> AppChooserRequest {
        AppChooserRequest {
            choices: choices.iter().map(|id| id.to_string()).collect(),
            ..AppChooserRequest::default()
        }
    }

    fn chosen(app_id: &str) -> Answer {
        (GRANTED, vec![("choice".to_owned(), app_id.to_owned())])
    }

    #[test]
    fn answers_with_the_application_picked() {
        let (mut queue, events) = queue();
        let answer = queue.push(caller(1), chooser(&["one", "two"]));
        let Event::AppChooser { ticket, .. } = events.try_recv().unwrap() else {
            panic!("no applications are shown");
        };
        // An answer for another kind of request does nothing
        queue.answer(ticket, Verdict::Allow(&[]));
        assert!(answer.try_recv().is_err());

        queue.answer(ticket, Verdict::Choose("two"));
        assert_eq!(answer.try_recv().unwrap(), chosen("two"));
    }

    #[test]
    fn never_answers_with_an_application_that_is_not_offered() {
        let (mut queue, events) = queue();
        let answer = queue.push(caller(1), chooser(&["one"]));
        let Event::AppChooser { ticket, .. } = events.try_recv().unwrap() else {
            panic!("no applications are shown");
        };
        queue.answer(ticket, Verdict::Choose("other"));
        assert_eq!(answer.try_recv().unwrap(), (ENDED, Vec::new()));
    }

    #[test]
    fn offers_new_choices() {
        let (mut queue, events) = queue();
        let first = queue.push(caller(1), chooser(&["one"]));
        let second = queue.push(caller(2), chooser(&["one"]));
        let Event::AppChooser { ticket, .. } = events.try_recv().unwrap() else {
            panic!("no applications are shown");
        };

        // The one that waits is told nothing until it is shown
        queue.update(&caller(2), vec!["three".into()]);
        assert!(events.try_recv().is_err());
        queue.update(&caller(1), vec!["two".into()]);
        assert_eq!(
            events.try_recv().unwrap(),
            Event::Choices {
                ticket,
                choices: vec!["two".into()]
            }
        );

        queue.answer(ticket, Verdict::Choose("two"));
        assert_eq!(first.try_recv().unwrap(), chosen("two"));
        let Event::AppChooser { ticket, request } = events.try_recv().unwrap() else {
            panic!("no applications are shown");
        };
        assert_eq!(request.choices, ["three"]);
        queue.answer(ticket, Verdict::Choose("three"));
        assert_eq!(second.try_recv().unwrap(), chosen("three"));
    }

    #[test]
    fn remembers_choices_that_came_first() {
        let (mut queue, events) = queue();
        queue.update(&caller(1), vec!["old".into()]);
        queue.update(&caller(1), vec!["new".into()]);
        let _answer = queue.push(caller(1), chooser(&["one"]));
        let Event::AppChooser { request, .. } = events.try_recv().unwrap() else {
            panic!("no applications are shown");
        };
        assert_eq!(request.choices, ["new"]);
        assert!(queue.updates.is_empty());
    }
}
