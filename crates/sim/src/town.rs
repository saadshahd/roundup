use crate::core::Core;
use crate::ledger::{Kind, Ledger, OrderId};
use crate::stage::Stage;
use crate::trace::{Note, Trace, given};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub const YOU: &str = "You";

#[derive(Clone, Debug)]
pub enum Act {
    Work(u64, u64),
}

pub struct Town {
    pub stage: Rc<Stage>,
    pub core: Rc<Core>,
    pub ledger: RefCell<Ledger>,
    pub trace: Rc<RefCell<Trace>>,
    plans: RefCell<BTreeMap<OrderId, Vec<Act>>>,
}

impl Town {
    pub fn new(stage: &Rc<Stage>, trace: &Rc<RefCell<Trace>>) -> Self {
        Self {
            stage: Rc::clone(stage),
            core: Core::new(stage),
            ledger: RefCell::default(),
            trace: Rc::clone(trace),
            plans: RefCell::default(),
        }
    }

    fn tell(&self, note: Note) {
        self.trace.borrow_mut().add(self.stage.now(), note);
    }

    pub fn give(&self, from: &str, to: &str, kind: Kind, text: &str, then: Vec<Act>) -> OrderId {
        let id = self.ledger.borrow_mut().give(from, to, kind, text);
        self.plans.borrow_mut().insert(id, then);
        self.tell(Note::new(from, given(kind, to, text)).to(to).order(id));
        id
    }

    pub fn reach(&self, agent: &str, via: &'static str, text: &str) -> Vec<Act> {
        let reader = (agent, agent);
        let found = self
            .ledger
            .borrow_mut()
            .reach(self.stage.now(), reader, via, text);
        let mut acts = Vec::new();
        for id in found {
            let times = self.ledger.borrow().orders[id].reached.len();
            let words = if times == 1 {
                acts.extend(self.plans.borrow().get(&id).cloned().unwrap_or_default());
                "starts on it"
            } else {
                "gets it again and starts on it again"
            };
            self.tell(Note {
                bad: times > 1,
                ..Note::new(agent, words).order(id)
            });
        }
        acts
    }
}
