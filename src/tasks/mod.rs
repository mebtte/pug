mod claim;
mod definition;
mod deletion;
mod dispatch;
mod history;
mod reboot;
mod recovery;
mod runner;
pub(crate) mod schedule;
pub(crate) mod storage;
mod store;
#[cfg(test)]
mod tests;
mod units;
mod worker;

use crate::audit::Actor;
use sqlx::SqlitePool;
use std::net::IpAddr;

pub(crate) use definition::{Action, Definition};
pub(crate) use dispatch::Manual;
pub(crate) use history::Run;
use schedule::Plan;
pub(crate) use store::Task;
pub(crate) use store::disarm;
pub(crate) use worker::{ensure_idle, run as run_worker};

#[derive(Clone)]
pub(crate) struct Tasks {
    db: SqlitePool,
    allowed: Vec<String>,
    client_ip: Option<IpAddr>,
    pub(crate) reboot: crate::reboot::request::Handler,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("Task or run no longer exists")]
    Missing,
    #[error("Task or timezone changed")]
    Conflict,
    #[error("Task already running")]
    Busy,
    #[error("Session revoked")]
    Expired,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

type Result<T> = std::result::Result<T, Error>;

impl Tasks {
    pub(crate) fn new(db: &SqlitePool, config: &crate::config::Tasks) -> Self {
        Self {
            db: db.clone(),
            allowed: config.users.clone(),
            client_ip: None,
            reboot: crate::reboot::request::now,
        }
    }

    pub(crate) fn with_ip(&self, ip: Option<IpAddr>) -> Self {
        Self {
            client_ip: ip,
            ..self.clone()
        }
    }

    pub(crate) fn users(&self) -> Vec<String> {
        runner::users(&self.allowed)
    }

    // A session may expire or be revoked while the client uploads a script.
    // Check again inside the same transaction that authorizes the change.
    async fn write(
        &self,
        token: &str,
    ) -> Result<(sqlx::Transaction<'static, sqlx::Sqlite>, Actor)> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let name = crate::auth::Accounts::session_on(&mut tx, token)
            .await?
            .ok_or(Error::Expired)?;
        Ok((
            tx,
            Actor {
                name,
                ip: self.client_ip,
            },
        ))
    }
}

pub(crate) fn preview(plans: &[Plan], zone: &str, now: i64) -> Result<Vec<i64>> {
    schedule::validate(plans).map_err(Error::Invalid)?;
    let next = schedule::next(plans, zone, now)?;
    if next.is_empty() && plans.iter().any(|p| p.enabled) {
        return Err(Error::Invalid("当前时区暂无可用的运行时间, 请调整计划"));
    }
    Ok(next)
}

fn validate_key(key: Option<&str>) -> Result<()> {
    if key.is_some_and(|k| {
        k.len() != 32
            || !k
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }) {
        return Err(Error::Invalid("请检查任务请求标识"));
    }
    Ok(())
}
