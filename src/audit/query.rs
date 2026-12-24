use super::{Category, DAY, DAYS, Outcome};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

const PAGE_SIZE: i64 = 20;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filter {
    page: Option<u32>,
    days: Option<i64>,
    category: Option<Category>,
    result: Option<Outcome>,
    q: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Record {
    id: i64,
    time: i64,
    category: Category,
    result: Outcome,
    action: String,
    detail: String,
    actor: String,
    ip: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    page: i64,
    page_size: i64,
    total: i64,
    timezone: String,
    records: Vec<Record>,
}

impl Filter {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.page == Some(0) || !matches!(self.days, None | Some(1 | 7 | 30 | DAYS)) {
            return Err("请检查日志页码和时间范围");
        }
        if self
            .q
            .as_ref()
            .is_some_and(|q| q.chars().count() > 100 || q.contains(char::is_control))
        {
            return Err("日志关键词限 100 个字符");
        }
        Ok(())
    }

    // Use a literal substring search so '%' and '_' in names remain searchable.
    fn select(&self, fields: &'static str, now: i64) -> QueryBuilder<'_, Sqlite> {
        let mut sql = QueryBuilder::new(fields);
        let days = self.days.unwrap_or(DAYS).clamp(1, DAYS);
        sql.push(" FROM history.audit_log WHERE time >= ")
            .push_bind(now - days * DAY);
        if let Some(category) = self.category {
            sql.push(" AND category = ").push_bind(category);
        }
        if let Some(result) = self.result {
            sql.push(" AND result = ").push_bind(result);
        }
        if let Some(q) = self.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            sql.push(" AND instr(lower(action || char(10) || detail || char(10) || actor || char(10) || coalesce(ip,'')), ")
                .push_bind(q.to_ascii_lowercase())
                .push(") > 0");
        }
        sql
    }
}

pub(crate) async fn read(pool: &SqlitePool, filter: &Filter, now: i64) -> anyhow::Result<Page> {
    // Count and read from one snapshot, with a strict cutoff even between prunes.
    let mut tx = pool.begin().await?;
    let total: i64 = filter
        .select("SELECT count(*)", now)
        .build_query_scalar()
        .fetch_one(&mut *tx)
        .await?;
    let page = i64::from(filter.page.unwrap_or(1)).clamp(1, ((total - 1) / PAGE_SIZE) + 1);
    let records = filter
        .select("SELECT *", now)
        .push(" ORDER BY time DESC, id DESC LIMIT ")
        .push_bind(PAGE_SIZE)
        .push(" OFFSET ")
        .push_bind((page - 1) * PAGE_SIZE)
        .build_query_as()
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Page {
        page,
        page_size: PAGE_SIZE,
        total,
        timezone: crate::system::local_timezone(),
        records,
    })
}
