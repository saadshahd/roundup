use contracts::{Actor, ActorKind};
use rpc::RpcError;

use crate::Daemon;

fn user_moves(actor: &Actor) -> Result<(), RpcError> {
    if actor.kind != ActorKind::User {
        return Err(RpcError::forbidden("only the user moves a Rail item"));
    }
    Ok(())
}

impl Daemon {
    pub(super) async fn rail_move_to_project(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::MoveToProjectParams,
    ) -> Result<contracts::agent::RailMove, RpcError> {
        user_moves(&conn.actor)?;
        self.agents.move_to_project(&p.id).await
    }

    pub(super) async fn rail_move_from_project(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::RailMove,
    ) -> Result<contracts::agent::RailMoved, RpcError> {
        user_moves(&conn.actor)?;
        self.agents.move_from_project(conn.actor.clone(), p).await
    }
}
