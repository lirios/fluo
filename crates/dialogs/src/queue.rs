// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The requests waiting for an answer. The first one is shown, and the others
//! wait for their turn.

use std::collections::VecDeque;

use async_channel::{Receiver, Sender};

use crate::{AccessRequest, Answer, ENDED, Event, GRANTED};

/// How many early `Close` calls are remembered
const CLOSED_LIMIT: usize = 32;

/// Who asked: the caller's unique name, which a peer-to-peer connection does
/// not have, and the ID it gave
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Caller {
    pub(crate) name: Option<String>,
    pub(crate) id: u32,
}

struct Pending {
    /// What the user interface calls it
    ticket: u32,
    caller: Caller,
    request: AccessRequest,
    reply: Sender<Answer>,
}

pub(crate) struct Queue {
    pending: VecDeque<Pending>,
    /// Closed before they arrived: calls are handled concurrently, so `Close`
    /// may get here first
    closed: VecDeque<Caller>,
    last_ticket: u32,
    sink: Box<dyn Fn(Event) + Send>,
}

impl Queue {
    /// `sink` must not call back into the service
    pub(crate) fn new(sink: Box<dyn Fn(Event) + Send>) -> Self {
        Self {
            pending: VecDeque::new(),
            closed: VecDeque::new(),
            last_ticket: 0,
            sink,
        }
    }

    pub(crate) fn emit(&self, event: Event) {
        (self.sink)(event);
    }

    /// Where the answer of a new request arrives
    pub(crate) fn push(&mut self, caller: Caller, mut request: AccessRequest) -> Receiver<Answer> {
        let (reply, answer) = async_channel::bounded(1);
        if let Some(index) = self.closed.iter().position(|closed| *closed == caller) {
            self.closed.remove(index);
            let _ = reply.try_send((ENDED, Vec::new()));
            return answer;
        }
        for choice in &mut request.choices {
            choice.selected = choice.pick(None);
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

    /// The user answered the request that is shown; anything else is stale.
    /// `selected` has a value for each of its choices, in their order.
    pub(crate) fn answer(&mut self, ticket: u32, response: u32, selected: &[String]) {
        if self.pending.front().is_none_or(|p| p.ticket != ticket) {
            return;
        }
        let Some(pending) = self.pending.pop_front() else {
            return;
        };
        let choices = if response == GRANTED {
            pending
                .request
                .choices
                .iter()
                .enumerate()
                .map(|(index, choice)| {
                    let value = selected.get(index).map(String::as_str);
                    (choice.id.clone(), choice.pick(value))
                })
                .collect()
        } else {
            Vec::new()
        };
        let _ = pending.reply.try_send((response, choices));
        self.show();
    }

    /// The caller takes back a request
    pub(crate) fn close(&mut self, caller: &Caller) {
        if !self.end(|pending| pending.caller == *caller) {
            if self.closed.len() == CLOSED_LIMIT {
                self.closed.pop_front();
            }
            self.closed.push_back(caller.clone());
        }
    }

    /// The connection `name` is not the portal any more
    pub(crate) fn drop_caller(&mut self, name: &str) {
        self.closed
            .retain(|caller| caller.name.as_deref() != Some(name));
        self.end(|pending| pending.caller.name.as_deref() == Some(name));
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
            self.emit(Event::Access {
                ticket: pending.ticket,
                request: pending.request.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::{Choice, DENIED};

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
    fn shows_one_at_a_time() {
        let (mut queue, events) = queue();
        let first = queue.push(caller(1), request("first"));
        let second = queue.push(caller(2), request("second"));
        let (ticket, title) = shown(&events);
        assert_eq!(title, "first");
        assert!(events.try_recv().is_err());

        queue.answer(ticket, GRANTED, &[]);
        assert_eq!(first.try_recv().unwrap(), (GRANTED, Vec::new()));
        let (next, title) = shown(&events);
        assert_eq!(title, "second");

        // A second answer for the first one does nothing to the second
        queue.answer(ticket, GRANTED, &[]);
        assert!(second.try_recv().is_err());
        queue.answer(next, DENIED, &[]);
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
        for id in 0..2 * CLOSED_LIMIT as u32 {
            queue.close(&caller(id));
        }
        assert_eq!(queue.closed.len(), CLOSED_LIMIT);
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

        queue.answer(
            ticket,
            GRANTED,
            &["true".into(), "".into(), "b".into(), "maybe".into()],
        );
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
}
