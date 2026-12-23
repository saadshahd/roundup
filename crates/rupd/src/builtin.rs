//! Methods the Daemon answers itself: `daemon.*`, `events.*`, `provenance.*`.

use std::io::{BufRead, BufReader};

use contracts::describe::{self, DescribeParams, MethodDescription};
use contracts::methods;
use contracts::{
    AttestParams, HistoryParams, IdentifyParams, SubscribeParams, SubscribeResult, TouchedParams,
};
use rpc::RpcError;
use serde_json::json;

use crate::{Conn, Daemon};

const DESCRIBED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/methods.gz"));

fn described(method: &str) -> Result<Option<MethodDescription>, RpcError> {
    for line in BufReader::new(flate2::read::GzDecoder::new(DESCRIBED)).lines() {
        let line = line.map_err(RpcError::internal)?;
        if let Some((name, description)) = line.split_once('\t')
            && name == method
        {
            return serde_json::from_str(description)
                .map(Some)
                .map_err(RpcError::internal);
        }
    }
    Ok(None)
}

impl Daemon {
    pub(crate) async fn daemon_ping(&self, _conn: &mut Conn) -> Result<contracts::Ping, RpcError> {
        self.agents.wait_unlocked();
        serde_json::from_str(&ping_json(self)).map_err(RpcError::internal)
    }

    pub(crate) async fn daemon_busy(
        &self,
        _conn: &mut Conn,
    ) -> Result<Vec<contracts::BusyRow>, RpcError> {
        Ok(rpc::busy::snapshot())
    }

    pub(crate) async fn daemon_methods(&self, _conn: &mut Conn) -> Result<Vec<String>, RpcError> {
        Ok(methods::method_names()
            .into_iter()
            .map(String::from)
            .collect())
    }

    pub(crate) async fn api_list(
        &self,
        _conn: &mut Conn,
    ) -> Result<describe::MethodList, RpcError> {
        Ok(describe::list())
    }

    pub(crate) async fn api_describe(
        &self,
        _conn: &mut Conn,
        p: DescribeParams,
    ) -> Result<MethodDescription, RpcError> {
        if let Some(found) = described(&p.method)? {
            return Ok(found);
        }
        if describe::EVENT_NAMES.contains(&p.method.as_str()) {
            return Err(RpcError::new(
                rpc::code::METHOD_NOT_FOUND,
                format!(
                    "method not found: {} is an Event, not a method; receive Events with events.subscribe",
                    p.method
                ),
            ));
        }
        let hint = describe::closest(&p.method)
            .map_or_else(String::new, |name| format!("; closest: {name}"));
        Err(RpcError::new(
            rpc::code::METHOD_NOT_FOUND,
            format!("method not found: {}{hint}", p.method),
        ))
    }

    pub(crate) async fn daemon_identify(
        &self,
        conn: &mut Conn,
        p: IdentifyParams,
    ) -> Result<(), RpcError> {
        if p.actor.kind == contracts::ActorKind::User {
            return Err(RpcError::forbidden(
                "no connection claims to be the user; the App attests with app.attest",
            ));
        }
        // LK6: the App's relayed `link.read` is the one Ext claim, fixed and made only after attest.
        let relay = conn.attested && p.actor.id == "app" && p.actor.parent.is_none();
        if p.actor.kind == contracts::ActorKind::Ext && !relay {
            return Err(RpcError::forbidden(
                "no connection claims an Extension; an Extension's calls come on its own stdio",
            ));
        }
        conn.actor = p.actor;
        Ok(())
    }

    /// EP1: a wrong secret changes nothing.
    pub(crate) async fn app_attest(
        &self,
        conn: &mut Conn,
        p: AttestParams,
    ) -> Result<(), RpcError> {
        use subtle::ConstantTimeEq;
        let stored = self
            .attest_secret
            .get()
            .map(Vec::as_slice)
            .unwrap_or_default();
        // `ct_eq` on slices of different lengths is false without comparing bytes.
        if stored.is_empty() || !bool::from(stored.ct_eq(p.secret.as_bytes())) {
            return Err(RpcError::forbidden("the secret is not this start's"));
        }
        conn.attested = true;
        Ok(())
    }

    /// EP1: the secret an App that started this Daemon holds; set once, before serving.
    pub fn set_attest_secret(&self, secret: &str) {
        let _ = self.attest_secret.set(secret.as_bytes().to_vec());
    }

    pub(crate) async fn provenance_history(
        &self,
        _conn: &mut Conn,
        p: HistoryParams,
    ) -> Result<Vec<contracts::Touch>, RpcError> {
        self.touches.history(&p.item).map_err(RpcError::internal)
    }

    pub(crate) async fn provenance_touched(
        &self,
        _conn: &mut Conn,
        p: TouchedParams,
    ) -> Result<Vec<contracts::Touch>, RpcError> {
        self.touches
            .touched(&p.actor_id)
            .map_err(RpcError::internal)
    }

    /// D11: a bad `after` fails here, before any Event is sent.
    pub(crate) async fn events_subscribe(
        &self,
        conn: &mut Conn,
        params: Option<SubscribeParams>,
    ) -> Result<SubscribeResult, RpcError> {
        let mut events = self.bus.subscribe_after(params.unwrap_or_default())?;
        let head = events.head();
        let frames = conn.events.clone();
        let sees = conn
            .guest
            .as_ref()
            .map(|guest| self.guest_sees(&guest.workstream));
        tokio::spawn(async move {
            loop {
                let event = tokio::select! {
                    _ = frames.closed() => return,
                    event = events.next_published() => event,
                };
                let Some(event) = event else { return };
                if let Some(sees) = &sees
                    && !event.event().is_ok_and(|event| sees(&event))
                {
                    continue;
                }
                if frames
                    .send(crate::connection::Frame::Shared(event.line()))
                    .is_err()
                {
                    return;
                }
            }
        });
        Ok(SubscribeResult { head })
    }
}

/// R16: ping writes only the fingerprint; the A38 method list made each round trip
/// parse 2.7 KB. The separate `daemon.methods` read serves contract mismatches.
pub(crate) fn ping_json(daemon: &Daemon) -> String {
    static CONTRACT: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| json!({ "fingerprint": methods::fingerprint() }).to_string());
    format!(
        r#"{{"pong":true,"pid":{},"project":{},"projectKey":{},"contract":{}}}"#,
        std::process::id(),
        json!(daemon.project),
        json!(daemon.project_key),
        *CONTRACT,
    )
}
