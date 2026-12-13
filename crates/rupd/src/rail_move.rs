//! RM9814: the Rail move's two calls, the user's own.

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
    /// `rail.moveToProject`: read the item to move and what goes with it.
    pub(super) async fn rail_move_to_project(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::MoveToProjectParams,
    ) -> Result<contracts::agent::RailMove, RpcError> {
        user_moves(&conn.actor)?;
        self.agents.move_to_project(&p.id).await
    }

    /// `rail.moveFromProject`: bring a moved item in, whole or not at all.
    pub(super) async fn rail_move_from_project(
        &self,
        conn: &mut crate::Conn,
        p: contracts::agent::RailMove,
    ) -> Result<contracts::agent::RailMoved, RpcError> {
        user_moves(&conn.actor)?;
        self.agents.move_from_project(conn.actor.clone(), p).await
    }
}
