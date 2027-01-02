use crate::{Conn, Daemon};
use contracts::ActorKind;
use rpc::RpcError;
use std::sync::Arc;

impl Daemon {
    pub(super) async fn daemon_get_naming(
        &self,
        conn: &mut Conn,
    ) -> Result<contracts::project::NamingSettings, RpcError> {
        user_naming(conn)?;
        let db = self.naming.lock();
        crate::data::read_naming(&db).map_err(RpcError::internal)
    }

    pub(super) async fn daemon_set_naming(
        &self,
        conn: &mut Conn,
        settings: contracts::project::NamingSettings,
    ) -> Result<(), RpcError> {
        user_naming(conn)?;
        if settings.naming_guide.trim().is_empty() {
            return Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                "Enter a naming guide before saving.",
            ));
        }
        let db = self.naming.lock();
        crate::data::write_naming(&db, &settings).map_err(RpcError::internal)
    }

    pub(super) async fn daemon_get_reporting(
        &self,
        conn: &mut Conn,
    ) -> Result<contracts::project::ReportingSettings, RpcError> {
        user_reporting(conn)?;
        crate::data::read_reporting(&self.naming.lock()).map_err(RpcError::internal)
    }

    pub(super) async fn daemon_set_reporting(
        &self,
        conn: &mut Conn,
        settings: contracts::project::ReportingSettings,
    ) -> Result<(), RpcError> {
        user_reporting(conn)?;
        crate::data::write_reporting(&self.naming.lock(), &settings).map_err(RpcError::internal)
    }

    pub(super) async fn share_open(
        &self,
        _conn: &mut Conn,
        params: contracts::share::OpenParams,
    ) -> Result<contracts::share::OpenKnock, RpcError> {
        let dir = self.data_dir.join("share");
        std::fs::create_dir_all(&dir).map_err(RpcError::internal)?;
        self.opened
            .open(&dir, &params.link)
            .map_err(|cause| RpcError::new(rpc::code::INVALID_PARAMS, cause))
    }

    pub(super) async fn share_withdraw(
        &self,
        _conn: &mut Conn,
        params: contracts::share::OpenParams,
    ) -> Result<contracts::share::OpenKnock, RpcError> {
        self.opened
            .withdraw(&params.link)
            .map_err(RpcError::not_found)
    }

    pub(super) async fn share_copy(
        &self,
        _conn: &mut Conn,
        params: contracts::share::OpenParams,
    ) -> Result<contracts::share::ShareCopy, RpcError> {
        self.opened.copy(&params.link).map_err(RpcError::not_found)
    }

    pub(super) async fn share_edit(
        &self,
        _conn: &mut Conn,
        params: contracts::share::EditParams,
    ) -> Result<contracts::share::Edited, RpcError> {
        let result = self
            .opened
            .edit(&params.link, &params.method, params.params)
            .await?;
        Ok(contracts::share::Edited { result })
    }

    fn the_share(&self) -> Result<&Arc<crate::share::Share>, RpcError> {
        self.share.get().ok_or_else(|| {
            RpcError::new(rpc::code::INVALID_PARAMS, "Sharing is off in this build.")
        })
    }

    fn share_failure(err: crate::share::ShareError) -> RpcError {
        RpcError::new(rpc::code::INVALID_PARAMS, err.to_string())
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn share_start(
        &self,
        _conn: &mut Conn,
        params: contracts::share::StartShareParams,
    ) -> Result<contracts::share::ShareLink, RpcError> {
        let share = Arc::clone(self.the_share()?);
        let relay = crate::data::read_relay(&self.naming.lock()).map_err(RpcError::internal)?;
        let workstream = params.workstream;
        tokio::task::spawn_blocking(move || {
            share.set_relay(&relay);
            share.start(&workstream)
        })
        .await
        .map_err(RpcError::internal)?
        .map_err(Self::share_failure)
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn share_stop(
        &self,
        _conn: &mut Conn,
        params: contracts::share::ShareParams,
    ) -> Result<(), RpcError> {
        let share = Arc::clone(self.the_share()?);
        tokio::task::spawn_blocking({
            let share = Arc::clone(&share);
            move || share.stop(&params.workstream)
        })
        .await
        .map_err(RpcError::internal)?;
        self.tell_knocks(&share);
        Ok(())
    }

    pub(crate) fn tell_knocks(&self, share: &crate::share::Share) {
        *self.rail_told.knocks.lock() = share.waiting();
        self.rail_told.recheck.notify_one();
    }

    pub(super) async fn share_revoke(
        &self,
        _conn: &mut Conn,
        params: contracts::share::ShareParams,
    ) -> Result<(), RpcError> {
        self.the_share()?.revoke(&params.workstream);
        Ok(())
    }

    pub(super) async fn share_knocks(
        &self,
        _conn: &mut Conn,
        params: contracts::share::ShareParams,
    ) -> Result<contracts::share::Knocks, RpcError> {
        Ok(contracts::share::Knocks {
            knocks: self.the_share()?.knocks(&params.workstream),
        })
    }

    fn peer_nodekey(conn: &Conn) -> Result<String, RpcError> {
        conn.peer_key.clone().ok_or_else(|| {
            RpcError::new(
                rpc::code::INVALID_PARAMS,
                "This call comes over a Share address.",
            )
        })
    }

    pub(super) async fn share_knock(
        &self,
        conn: &mut Conn,
        params: contracts::share::KnockParams,
    ) -> Result<contracts::share::KnockChallenge, RpcError> {
        let peer = Self::peer_nodekey(conn)?;
        self.the_share()?
            .knock(&params.link, &peer, &params.nodekey)
            .map_err(Self::share_failure)
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn share_prove(
        &self,
        conn: &mut Conn,
        params: contracts::share::ProveParams,
    ) -> Result<contracts::share::Knock, RpcError> {
        let peer = Self::peer_nodekey(conn)?;
        let share = Arc::clone(self.the_share()?);
        let knock = tokio::task::spawn_blocking({
            let share = Arc::clone(&share);
            move || share.prove(&peer, &params)
        })
        .await
        .map_err(RpcError::internal)?
        .map_err(Self::share_failure)?;
        self.tell_knocks(&share);
        Ok(knock)
    }

    pub(super) async fn share_join(
        &self,
        conn: &mut Conn,
        params: contracts::share::JoinParams,
    ) -> Result<contracts::share::ShareSnapshot, RpcError> {
        let peer = Self::peer_nodekey(conn)?;
        self.bind_guest(conn, &params.workstream, &params.login, &peer, None)?;
        self.push_to_guest(conn);
        let name = self
            .rail()
            .await?
            .into_iter()
            .find(|node| node.id == params.workstream)
            .map(|node| node.name.clone())
            .unwrap_or_default();
        Ok(contracts::share::ShareSnapshot {
            workstream: params.workstream,
            name,
            owner: String::new(),
            agents: Vec::new(),
        })
    }

    pub(super) async fn share_accept(
        &self,
        conn: &mut Conn,
        params: contracts::share::DecideParams,
    ) -> Result<(), RpcError> {
        let share = self.the_share()?;
        let attested = crate::share::Attestation::of(conn).map_err(Self::share_failure)?;
        let workstream = share.workstream_of(&params.knock);
        let guest = share
            .accept(&attested, &params.knock)
            .map_err(Self::share_failure)?;
        if let Some(workstream) = workstream {
            self.admit_guest(&workstream, &guest.login, &guest.nodekey);
        }
        self.tell_knocks(share);
        Ok(())
    }

    pub(super) async fn share_deny(
        &self,
        conn: &mut Conn,
        params: contracts::share::DecideParams,
    ) -> Result<(), RpcError> {
        let share = self.the_share()?;
        let attested = crate::share::Attestation::of(conn).map_err(Self::share_failure)?;
        share
            .deny(&attested, &params.knock)
            .map_err(Self::share_failure)?;
        self.tell_knocks(share);
        Ok(())
    }

    pub(super) async fn share_remove(
        &self,
        conn: &mut Conn,
        params: contracts::share::RemoveGuestParams,
    ) -> Result<(), RpcError> {
        let share = self.the_share()?;
        let attested = crate::share::Attestation::of(conn).map_err(Self::share_failure)?;
        share
            .remove(&attested, &params.workstream, &params.login)
            .map_err(Self::share_failure)?;
        self.remove_guest(&params.workstream, &params.login);
        Ok(())
    }

    pub(super) async fn share_relay(
        &self,
        _conn: &mut Conn,
    ) -> Result<contracts::share::ShareRelay, RpcError> {
        let relay = crate::data::read_relay(&self.naming.lock()).map_err(RpcError::internal)?;
        Ok(contracts::share::ShareRelay { relay })
    }

    pub(super) async fn share_set_relay(
        &self,
        _conn: &mut Conn,
        params: contracts::share::ShareRelay,
    ) -> Result<(), RpcError> {
        let relay = params.relay.trim().to_owned();
        crate::data::write_relay(&self.naming.lock(), &relay).map_err(RpcError::internal)?;
        if let Some(share) = self.share.get() {
            share.set_relay(&relay);
        }
        Ok(())
    }

    pub(super) async fn phone_state(
        &self,
        _conn: &mut Conn,
    ) -> Result<contracts::phone::PhoneSwitch, RpcError> {
        Ok(contracts::phone::PhoneSwitch {
            on: self.phone().enabled(),
        })
    }

    pub(super) async fn phone_set_on(
        &self,
        _conn: &mut Conn,
        switch: contracts::phone::PhoneSwitch,
    ) -> Result<(), RpcError> {
        self.set_phone_access(switch.on)
            .await
            .map_err(RpcError::internal)
    }

    pub(super) async fn phone_add(
        &self,
        _conn: &mut Conn,
    ) -> Result<contracts::phone::PhoneAdd, RpcError> {
        if let Some(reply) = self.relay("phone.add", ()).await {
            return reply;
        }
        self.phone().add().map_err(RpcError::internal)
    }

    pub(super) async fn phone_list(
        &self,
        _conn: &mut Conn,
    ) -> Result<Vec<contracts::phone::PhoneSession>, RpcError> {
        if let Some(reply) = self.relay("phone.list", ()).await {
            return reply;
        }
        Ok(self
            .signed_in_phones()
            .into_iter()
            .map(|phone| contracts::phone::PhoneSession {
                id: phone.id,
                name: phone.label,
                open: phone.open,
                last_seen_secs: u32::try_from(phone.last_seen.as_secs()).unwrap_or(u32::MAX),
            })
            .collect())
    }

    pub(super) async fn phone_sign_out(
        &self,
        _conn: &mut Conn,
        phone: contracts::phone::PhoneId,
    ) -> Result<(), RpcError> {
        if let Some(reply) = self.relay("phone.signOut", &phone).await {
            return reply;
        }
        if self.sign_out_phone(phone.id) {
            Ok(())
        } else {
            Err(RpcError::not_found(format!("no phone {}", phone.id)))
        }
    }

    pub(super) async fn guard_refused(
        &self,
        _conn: &mut Conn,
    ) -> Result<Vec<contracts::guard::Program>, RpcError> {
        Ok(self.refused.lock().clone())
    }

    pub(super) async fn phone_looking(
        &self,
        _conn: &mut Conn,
    ) -> Result<Vec<contracts::phone::PhoneLook>, RpcError> {
        if let Some(reply) = self.relay("phone.looking", ()).await {
            return reply;
        }
        Ok(self.phone().looking())
    }

    pub(super) async fn phone_disconnect(
        &self,
        _conn: &mut Conn,
        phone: contracts::phone::PhoneId,
    ) -> Result<(), RpcError> {
        if let Some(reply) = self.relay("phone.disconnect", &phone).await {
            return reply;
        }
        if self.phone().disconnect(phone.id).await {
            Ok(())
        } else {
            Err(RpcError::not_found(format!("no phone {}", phone.id)))
        }
    }

    pub(super) async fn phone_hidden(&self, _conn: &mut Conn) -> Result<Vec<String>, RpcError> {
        Ok(self.phone().hidden())
    }

    pub(super) async fn phone_set_hidden(
        &self,
        _conn: &mut Conn,
        flag: contracts::phone::NoPhoneAccess,
    ) -> Result<(), RpcError> {
        self.phone()
            .set_hidden(&flag.node, flag.on)
            .await
            .map_err(RpcError::internal)
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn data_fork(
        &self,
        conn: &mut Conn,
        params: contracts::data::ForkParams,
    ) -> Result<contracts::data::ForkResult, RpcError> {
        if conn.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not fork the data folder",
            ));
        }
        let params = crate::fork::ForkRequest::try_from(params)
            .map_err(|message| RpcError::new(rpc::code::INVALID_PARAMS, message))?;
        let root = crate::data::naming_path(&self.data_dir)
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| self.data_dir.clone());
        tokio::task::spawn_blocking(move || crate::fork::fork(&root, &params))
            .await
            .map_err(RpcError::internal)?
    }

    pub(super) async fn shortcuts_export(
        &self,
        conn: &mut Conn,
        p: contracts::link::ShortcutFileExport,
    ) -> Result<(), RpcError> {
        if conn.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not export shortcuts"));
        }
        if !std::path::Path::new(&p.path).is_absolute() {
            return Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!("export path must be absolute: {}", p.path),
            ));
        }
        let text = serde_json::to_string_pretty(&p.keys).map_err(RpcError::internal)?;
        std::fs::write(&p.path, text + "\n").map_err(|err| {
            RpcError::new(
                rpc::code::INTERNAL,
                format!("cannot export to {}: {err}", p.path),
            )
        })
    }

    pub(super) async fn agent_wake(
        &self,
        conn: &mut Conn,
        params: contracts::agent::WakeParams,
    ) -> Result<contracts::agent::Woken, RpcError> {
        let waker = self
            .waker()
            .ok_or_else(|| RpcError::internal("messages are not open"))?;
        waker.ask(&conn.actor, params).await
    }

    pub(super) async fn agent_wait_end(
        &self,
        conn: &mut Conn,
        params: contracts::agent::WaitEndParams,
    ) -> Result<contracts::agent::WaitEnded, RpcError> {
        self.end_wait(&conn.actor, params).await
    }

    pub(super) async fn agent_check_report(
        &self,
        conn: &mut Conn,
        params: contracts::agent::CheckReportParams,
    ) -> Result<(), RpcError> {
        let to = params.agent.clone();
        let notes = self
            .agents
            .check_report(&self.ctx(conn.actor.clone()), params)?;
        for body in notes {
            self.reader()
                .call::<contracts::message::Message>(
                    "message",
                    "message.send",
                    serde_json::json!({"to": to, "kind": "note", "body": body}),
                    conn.actor.clone(),
                )
                .await
                .map_err(|err| {
                    RpcError::new(
                        err.code,
                        format!("Check recorded; note not sent: {}", err.message),
                    )
                })?;
        }
        Ok(())
    }

    pub(super) async fn message_retry_delivery(
        &self,
        conn: &mut Conn,
        id: contracts::agent::NodeId,
    ) -> Result<(), RpcError> {
        if conn.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not retry a delivery"));
        }
        let messages = self
            .sender
            .get()
            .ok_or_else(|| RpcError::internal("Message holder is unavailable"))?;
        match messages.retry_delivery(&id.id).await {
            Some(why) => Err(RpcError::conflict(format!("Nothing was sent: {why}"))),
            None => Ok(()),
        }
    }

    pub(super) async fn agent_restart_mode(
        &self,
        conn: &mut Conn,
        p: contracts::agent::ModeRestartParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.restart_mode(&conn.actor, p).await
    }

    pub(super) async fn agent_call_it_a_day(
        &self,
        _conn: &mut Conn,
        p: contracts::agent::CallItADayParams,
    ) -> Result<contracts::agent::CalledItADay, RpcError> {
        self.call_it_a_day(p).await
    }

    pub(super) async fn rail_start_door(
        &self,
        conn: &mut Conn,
        p: contracts::agent::StartDoorParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.start_door(&conn.actor, p).await
    }

    pub(super) async fn agent_pick_up(
        &self,
        conn: &mut Conn,
        p: contracts::agent::PickUpParams,
    ) -> Result<contracts::agent::PickUpResult, RpcError> {
        self.pick_up(&conn.actor, p).await
    }

    pub(super) async fn agent_handoff(
        &self,
        conn: &mut Conn,
        p: contracts::agent::HandoffParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.handoff(&conn.actor, p).await
    }

    pub(super) async fn todo_start_workstream(
        &self,
        conn: &mut Conn,
        p: contracts::workstream::StartWorkstreamParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        user_queue(conn)?;
        self.queuer().start_workstream(&conn.actor, p).await
    }

    pub(super) async fn workstream_queue(
        &self,
        _conn: &mut Conn,
    ) -> Result<contracts::workstream::QueueState, RpcError> {
        self.queuer().state().await
    }

    pub(super) async fn workstream_dequeue(
        &self,
        conn: &mut Conn,
        p: contracts::workstream::QueuedWorkstream,
    ) -> Result<(), RpcError> {
        user_queue(conn)?;
        self.queuer().dequeue(p).await
    }

    pub(super) async fn workstream_start_now(
        &self,
        conn: &mut Conn,
        p: contracts::workstream::QueuedWorkstream,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        user_queue(conn)?;
        self.queuer().start_now(&conn.actor, p).await
    }
}

fn user_naming(conn: &Conn) -> Result<(), RpcError> {
    if conn.actor.kind == ActorKind::Ext {
        return Err(RpcError::forbidden(
            "an Extension may not control global naming preferences",
        ));
    }
    Ok(())
}

fn user_reporting(conn: &Conn) -> Result<(), RpcError> {
    if conn.actor.kind != ActorKind::User {
        return Err(RpcError::forbidden(
            "only the user may switch automatic reports",
        ));
    }
    Ok(())
}

fn user_queue(conn: &Conn) -> Result<(), RpcError> {
    if conn.actor.kind != ActorKind::User {
        return Err(RpcError::forbidden(
            "only the user starts a Workstream or changes the Queue",
        ));
    }
    Ok(())
}
