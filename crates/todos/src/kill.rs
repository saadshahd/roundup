use contracts::todo::TodoId;
use contracts::{Actor, EventData};
use rpc::{Ctx, RpcError};

use crate::Todos;
use crate::error::Error;
use crate::store::parse_creator;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kill {
    pub id: u32,
    pub title: String,
    pub metric: Option<String>,
    pub kill_on: String,
    pub owner: Option<Actor>,
}

impl Kill {
    #[must_use]
    pub fn body(&self) -> String {
        let mut title = self.title.replace('\n', " ");
        let mut metric = self.metric.clone();
        let build = |title: &str, metric: Option<&str>| {
            let mut body = format!("[kill date] todo {}: {title}", self.id);
            if let Some(metric) = metric {
                body.push_str(&format!("\nmetric: {metric}"));
            }
            body.push_str(&format!("\nkill_on: {}", self.kill_on));
            body
        };
        while build(&title, metric.as_deref()).len() > 512 {
            if title.chars().count() > 80 {
                title = cut(&title, title.chars().count() - 1);
            } else if let Some(text) = metric.as_deref().filter(|text| text.chars().count() > 40) {
                metric = Some(cut(text, text.chars().count() - 1));
            } else {
                title = cut(&title, title.chars().count() - 1);
            }
        }
        build(&title, metric.as_deref())
    }
}

fn cut(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

impl Todos {
    pub fn unfired_kills(&self) -> Result<Vec<Kill>, RpcError> {
        let store = self.store()?;
        let mut stmt = store
            .db
            .prepare(
                "SELECT id, title, metric, kill_on, owner FROM todos
                 WHERE done = 0 AND kill_on IS NOT NULL AND kill_fired IS NOT kill_on
                 ORDER BY kill_on, id",
            )
            .map_err(Error::from)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(Error::from)?;
        let mut kills = Vec::new();
        for row in rows {
            let (id, title, metric, kill_on, owner) = row.map_err(Error::from)?;
            kills.push(Kill {
                id,
                title,
                metric,
                kill_on,
                owner: owner
                    .map(|text| parse_creator(&text))
                    .transpose()
                    .map_err(Error::from)?,
            });
        }
        Ok(kills)
    }

    pub fn mark_kill_fired(&self, id: u32, kill_on: &str) -> Result<bool, RpcError> {
        let changed = self
            .store()?
            .db
            .execute(
                "UPDATE todos SET kill_fired = ?2
                 WHERE id = ?1 AND done = 0 AND kill_on = ?2 AND kill_fired IS NOT ?2",
                rusqlite::params![id, kill_on],
            )
            .map_err(Error::from)?;
        Ok(changed == 1)
    }

    pub fn fire_kill_for_user(&self, ctx: &Ctx, kill: &Kill) -> Result<bool, RpcError> {
        if !self.mark_kill_fired(kill.id, &kill.kill_on)? {
            return Ok(false);
        }
        self.store()?
            .add_comment(kill.id, &Actor::daemon(), &kill.body())?;
        ctx.emit(EventData::TodoCommented(TodoId { id: kill.id }));
        Ok(true)
    }
}
