use super::monitor::State;
use serde::Serialize;
use sqlx::SqlitePool;

const RETENTION: i64 = 30 * 86_400;
const PAGE: i64 = 20;

#[derive(Serialize, sqlx::FromRow)]
pub struct Event {
    pub id: i64,
    pub time: i64,
    pub name: String,
    pub ssid: String,
    pub event: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct History {
    pub total: i64,
    pub names: Vec<String>,
    pub items: Vec<Event>,
}

pub async fn initialize(pool: &SqlitePool) -> anyhow::Result<()> {
    // Use the host-only attachment. The portable main database never sees SSIDs.
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS history.wifi_monitor (
            name TEXT PRIMARY KEY, state TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS history.wifi_event (
            id INTEGER PRIMARY KEY, time INTEGER NOT NULL, name TEXT NOT NULL,
            ssid TEXT NOT NULL, event TEXT NOT NULL, reason TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS history.wifi_time ON wifi_event(time DESC, id DESC);
        CREATE INDEX IF NOT EXISTS history.wifi_card ON wifi_event(name,time DESC, id DESC);",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn prune(pool: &SqlitePool, now: i64) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM history.wifi_event WHERE time < ?")
        .bind(now - RETENTION)
        .execute(pool)
        .await?;
    Ok(())
}

pub(super) async fn read(
    pool: &SqlitePool,
    name: Option<&str>,
    page: u32,
    now: i64,
) -> anyhow::Result<History> {
    let mut tx = pool.begin().await?;
    let cutoff = now - RETENTION;
    let names = sqlx::query_scalar(
        "SELECT DISTINCT name FROM history.wifi_event WHERE time >= ? ORDER BY name",
    )
    .bind(cutoff)
    .fetch_all(&mut *tx)
    .await?;
    let total = sqlx::query_scalar(
        "SELECT count(*) FROM history.wifi_event WHERE time >= ? AND (? IS NULL OR name = ?)",
    )
    .bind(cutoff)
    .bind(name)
    .bind(name)
    .fetch_one(&mut *tx)
    .await?;
    let items = sqlx::query_as(
        "SELECT * FROM history.wifi_event WHERE time >= ? AND (? IS NULL OR name = ?)
        ORDER BY time DESC, id DESC LIMIT ? OFFSET ?",
    )
    .bind(cutoff)
    .bind(name)
    .bind(name)
    .bind(PAGE)
    .bind(i64::from(page.saturating_sub(1)) * PAGE)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(History {
        total,
        names,
        items,
    })
}

pub(super) async fn load(pool: &SqlitePool, name: &str) -> anyhow::Result<State> {
    let state: Option<String> =
        sqlx::query_scalar("SELECT state FROM history.wifi_monitor WHERE name=?")
            .bind(name)
            .fetch_optional(pool)
            .await?;
    Ok(state
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default())
}

pub(super) async fn save(
    pool: &SqlitePool,
    name: &str,
    state: &State,
    events: &[Event],
) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO history.wifi_monitor(name,state) VALUES (?,?)
         ON CONFLICT(name) DO UPDATE SET state=excluded.state",
    )
    .bind(name)
    .bind(serde_json::to_string(state)?)
    .execute(&mut *tx)
    .await?;
    for e in events {
        sqlx::query(
            "INSERT INTO history.wifi_event(time,name,ssid,event,reason) VALUES(?,?,?,?,?)",
        )
        .bind(e.time)
        .bind(name)
        .bind(&e.ssid)
        .bind(&e.event)
        .bind(&e.reason)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
