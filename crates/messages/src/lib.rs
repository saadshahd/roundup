mod clock;
pub mod continuation;
mod delivery;
pub mod digest;
#[doc(hidden)]
mod dispatch;
mod error;
pub mod evidence;
mod failure;
mod first_order;
mod flight;
mod handover;
mod inbox;
mod kept_back;
mod note_inbox;
mod plan;
mod pushes;
mod rail;
mod receiver_view;
mod removal;
pub mod restart;
mod resync;
mod retirement;
mod routes;
mod runtime;
#[doc(hidden)]
mod send;
mod step;
mod store;
mod typing;
mod urgent;
pub mod wake;

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};

use async_trait::async_trait;
use contracts::agent::RailNode;
use contracts::message::{
    ListParams, Message, MessageId, MessageKind, MessageStatus, Reason, Route, SendParams,
    SetRouteParams,
};
use contracts::{Actor, ActorKind, EventData, Kind, Verb};
#[cfg(test)]
use delivery::on_status;
use delivery::{
    Ending, Pick, accept_receiver, accept_reservation, binding, deliver_pending as nudge, emit_all,
    reconcile, start_listener,
};
pub use delivery::{closes, ended};
use dispatch::{is_receiver, item};
pub use error::Error;
use flight::confirm_ids;
pub use note_inbox::NoteInbox;
use rail::{load_rail_nodes, observe_rail_nodes};
use receiver_view::{gone_drops, idle_batch};
use resync::resync;
use rpc::{Bus, Ctx, Module, OpenError, RpcError, code};
use runtime::{Inner, guarded, lock, log_failure, trip};
use send::MAX_BODY_BYTES;
use serde_json::Value;
use step::Event;
use store::Store;
use tokio::sync::broadcast::error::RecvError;

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct Env {
    pub touches: Arc<provenance::Touches>,
    pub clock: Clock,
    pub fault: Fault,
}

pub type Fault = Arc<dyn Fn(&str) -> Result<(), Error> + Send + Sync>;

pub struct Messages {
    inner: Arc<Inner>,
}

#[cfg(test)]
mod test_log;
#[cfg(test)]
mod tests;
