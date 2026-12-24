//! Per-thread probes. Normal gameplay performs no formatting or event allocation.
use crate::{search::plan, sim::Lab};
use crossbeam_channel::{Receiver, Sender};
use std::{cell::RefCell, fmt::Debug};

#[derive(Debug)]
pub struct Event {
    pub line: usize,
    pub seen: Option<usize>,
    pub value: String,
}

enum Sink {
    Search(Sender<Event>),
    Motion(Vec<Event>, bool),
}
thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

#[inline]
pub fn hit(line: u32, value: Option<(&str, &dyn Debug)>) {
    emit(line, None, value, None);
}

pub fn visit(line: u32, seen: usize, i: usize) {
    emit(line, Some(seen), Some(("i", &i)), None);
}

pub fn slot(line: u32, name: &str, index: usize, value: &dyn Debug) {
    emit(line, None, Some((name, value)), Some(index));
}

fn emit(line: u32, seen: Option<usize>, value: Option<(&str, &dyn Debug)>, index: Option<usize>) {
    SINK.with_borrow_mut(|sink| {
        if matches!(sink, None | Some(Sink::Motion(_, false))) {
            return;
        }
        let event = Event {
            line: line as usize,
            seen,
            value: value.map_or_else(String::new, |(key, v)| match index {
                Some(i) => format!("{key}[{i}] = {v:.3?}"),
                None => format!("{key} = {v:.3?}"),
            }),
        };
        match sink {
            Some(Sink::Search(tx)) => {
                if tx.send(event).is_err() {
                    *sink = None;
                }
            }
            Some(Sink::Motion(events, _)) => events.push(event),
            None => {}
        }
    });
}

// A bounded queue keeps large maps independent of the total number of hits.
pub fn search(lab: &Lab) -> Receiver<Event> {
    let (tx, rx) = crossbeam_channel::bounded(32);
    let (map, start, goal, mode) = (lab.map.clone(), lab.start, lab.goal, lab.mode);
    std::thread::spawn(move || {
        SINK.set(Some(Sink::Search(tx)));
        plan(&map, start, goal, mode);
        SINK.set(None);
    });
    rx
}

pub fn finish_agent() {
    SINK.with_borrow_mut(|sink| {
        if let Some(Sink::Motion(_, active)) = sink {
            *active = false;
        }
    });
}

pub fn motion(lab: &mut Lab) -> Vec<Event> {
    SINK.set(Some(Sink::Motion(Vec::new(), true)));
    lab.step(1. / 120.);
    let Some(Sink::Motion(events, _)) = SINK.take() else {
        unreachable!()
    };
    events
}
