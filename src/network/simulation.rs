//! Local preview radios. The normal observer and history code run against a private database.
mod radios;

use super::{AccessPoint, Action, Wifi, backend::Outcome, history};
use anyhow::{Context, Result};
use radios::Radios;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    types::Json,
};
use std::{
    path::Path,
    sync::{Arc, RwLock},
};

#[derive(Clone)]
pub(super) struct Simulation {
    pool: SqlitePool,
    radios: Arc<RwLock<Radios>>,
}

impl Simulation {
    pub(super) async fn open(path: &Path) -> Result<(SqlitePool, Self)> {
        let file = path.to_str().context("Invalid simulation path")?.to_owned();
        // A separate history attachment keeps simulated events, profiles and policies together.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .after_connect(move |db, _| {
                let file = file.clone();
                Box::pin(async move {
                    sqlx::query("ATTACH DATABASE ? AS history")
                        .bind(file)
                        .execute(db)
                        .await?;
                    Ok(())
                })
            })
            // An empty main filename gives SQLite a temporary database. OPEN_MEMORY
            // would also make the attached history database disappear on restart.
            .connect_with(
                SqliteConnectOptions::new()
                    .filename("")
                    .create_if_missing(true),
            )
            .await?;
        history::initialize(&pool).await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS history.radios (
            id INTEGER PRIMARY KEY CHECK(id = 1), state TEXT NOT NULL
        )",
        )
        .execute(&pool)
        .await?;
        let radios = match sqlx::query_scalar::<_, Json<Radios>>(
            "SELECT state FROM history.radios WHERE id=1",
        )
        .fetch_optional(&pool)
        .await?
        {
            Some(Json(saved)) => saved,
            None => {
                // Persist even the initial profile IDs so the monitor can reconnect after restart.
                let initial = Radios::default();
                Self::save(&pool, &initial).await?;
                initial
            }
        };
        Ok((
            pool.clone(),
            Self {
                pool,
                radios: Arc::new(RwLock::new(radios)),
            },
        ))
    }

    async fn save(pool: &SqlitePool, radios: &Radios) -> Result<()> {
        sqlx::query("INSERT OR REPLACE INTO history.radios(id,state) VALUES (1,?)")
            .bind(Json(radios))
            .execute(pool)
            .await?;
        Ok(())
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.radios.read().unwrap().names()
    }

    pub(super) fn status(&self, name: &str) -> Wifi {
        self.radios
            .read()
            .unwrap()
            .status(name)
            .expect("selected simulation device")
    }

    pub(super) fn scan(&self) -> Vec<AccessPoint> {
        self.radios.read().unwrap().scan()
    }

    // The network observer lock serializes mutations. Publish only committed snapshots.
    async fn update(&self, apply: impl FnOnce(&mut Radios) -> Outcome<()>) -> Outcome<()> {
        let mut next = self.radios.read().unwrap().clone();
        apply(&mut next)?;
        Self::save(&self.pool, &next)
            .await
            .map_err(|_| "保存模拟 Wi-Fi 状态失败")?;
        *self.radios.write().unwrap() = next;
        Ok(())
    }

    pub(super) async fn change(&self, name: &str, action: &Action) -> Outcome<()> {
        self.update(|radios| radios.change(name, action)).await
    }

    pub(super) async fn drop_link(&self, name: &str) -> Outcome<()> {
        self.update(|radios| radios.drop_link(name)).await
    }
}
