//! Security and operational events share the root-only history of this host.
mod query;
#[cfg(test)]
mod tests;

use std::{net::IpAddr, time::Duration};

use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};

pub(crate) use query::{Filter, Page, read};

const DAYS: i64 = 90;
const DAY: i64 = 86_400;

#[derive(Clone, Copy, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub(crate) enum Category {
    Auth,
    System,
    Network,
    Tasks,
}

#[derive(Clone, Copy, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub(crate) enum Outcome {
    Success,
    Failure,
    Info,
}

pub(crate) struct Actor {
    pub name: String,
    pub ip: Option<IpAddr>,
}

impl Actor {
    pub fn local(name: &str) -> Self {
        Self {
            name: name.into(),
            ip: None,
        }
    }

    // Only accept explicit, bounded summaries. Raw requests, command output
    // and underlying error chains can all contain credentials.
    pub async fn write(
        &self,
        db: &mut SqliteConnection,
        category: Category,
        outcome: Outcome,
        action: &'static str,
        detail: &str,
    ) -> sqlx::Result<()> {
        let detail: String = detail
            .chars()
            .filter(|c| !c.is_control())
            .take(512)
            .collect();
        sqlx::query(
            "INSERT INTO history.audit_log(time,category,result,action,detail,actor,ip)
             VALUES(unixepoch(),?,?,?,?,?,?)",
        )
        .bind(category)
        .bind(outcome)
        .bind(action)
        .bind(detail)
        .bind(&self.name)
        .bind(self.ip.map(|ip| ip.to_string()))
        .execute(db)
        .await?;
        Ok(())
    }

    // An external action may already have taken effect. Report a logging
    // outage to the service journal without asking the client to repeat it.
    pub async fn record(
        &self,
        pool: &SqlitePool,
        category: Category,
        outcome: Outcome,
        action: &'static str,
        detail: &str,
    ) {
        let result = async {
            let mut db = pool.acquire().await?;
            self.write(&mut db, category, outcome, action, detail).await
        }
        .await;
        if let Err(error) = result {
            tracing::error!(%error, action, "Cannot record audit event");
        }
    }
}

pub(crate) async fn initialize(pool: &SqlitePool) -> sqlx::Result<()> {
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS history.audit_log (
            id INTEGER PRIMARY KEY, time INTEGER NOT NULL, category TEXT NOT NULL,
            result TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL,
            actor TEXT NOT NULL, ip TEXT
         );
         CREATE INDEX IF NOT EXISTS history.audit_time ON audit_log(time DESC, id DESC);",
    )
    .execute(pool)
    .await?;
    prune(pool, crate::system::unix_time() as i64).await
}

async fn prune(pool: &SqlitePool, now: i64) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM history.audit_log WHERE time < ?")
        .bind(now - DAYS * DAY)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) fn start(pool: &SqlitePool) {
    let pool = pool.clone();
    tokio::spawn(async move {
        // Expire idle hosts' logs even when nobody opens the panel.
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            if let Err(error) = prune(&pool, crate::system::unix_time() as i64).await {
                tracing::warn!(%error, "Cannot prune audit log");
            }
        }
    });
}
