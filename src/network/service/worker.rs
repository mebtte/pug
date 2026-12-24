use super::{Network, now};
use crate::audit::{
    Actor, Category,
    Outcome::{Failure, Success},
};
use crate::network::{Action, history, monitor::Observation};
use tokio::time::{self, Duration};

impl Network {
    pub fn start(self) {
        tokio::spawn(async move {
            let mut interval = time::interval(Duration::from_secs(1));
            interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
            let mut tick = 0u32;
            loop {
                interval.tick().await;
                if tick.is_multiple_of(3600)
                    && let Err(err) = history::prune(&self.pool, now()).await
                {
                    tracing::warn!(%err,"Cannot prune Wi-Fi history");
                }
                // Sample the kernel's link counter separately from the user-defined
                // check interval. Backend reads also catch roaming without carrier loss.
                let names = self.host.names();
                if let Ok(mut observers) = self.observers.try_lock() {
                    observers.cards.retain(|name, _| names.contains(name));
                }
                for name in names {
                    let generation = {
                        let Ok(observers) = self.observers.try_lock() else {
                            continue;
                        };
                        if !tick.is_multiple_of(5)
                            && observers
                                .cards
                                .get(&name)
                                .is_some_and(|o| o.link == self.host.link(&name))
                        {
                            continue;
                        }
                        observers.generation
                    };
                    // A slow backend read must leave the controls available.
                    // Discard its snapshot if a user intervened while it ran.
                    let wifi = self.host.status(&name).await;
                    let Ok(mut observers) = self.observers.try_lock() else {
                        continue;
                    };
                    if observers.generation != generation {
                        continue;
                    }
                    let observer = observers.cards.entry(name.clone()).or_default();
                    if wifi.issue.is_some() {
                        observer.link = self.host.link(&name);
                    } else if let Err(err) = self.check(&wifi, observer).await {
                        tracing::warn!(%err,"Cannot update Wi-Fi monitor");
                    }
                }
                tick = tick.wrapping_add(1);
            }
        });
    }

    async fn check(&self, wifi: &super::Wifi, observer: &mut Observation) -> anyhow::Result<()> {
        let mut state = self.observe(wifi, observer).await?;
        let previous = state.policy.last_check;
        let target = state.check(wifi, now());
        if previous != state.policy.last_check {
            history::save(&self.pool, &wifi.name, &state, &[]).await?;
        }
        if let Some(target) = target {
            let action = Action::Activate {
                id: target.id.clone(),
            };
            let result = self.execute(wifi, &action).await;
            let mut detail = format!("网卡 {}, 网络 {}", wifi.name, target.ssid);
            let outcome = match result {
                Ok(()) => Success,
                Err(reason) => {
                    detail.push_str(&format!(", {reason}"));
                    Failure
                }
            };
            Actor::local("系统")
                .record(
                    &self.audit,
                    Category::Network,
                    outcome,
                    "自动重连 Wi-Fi",
                    &detail,
                )
                .await;
            self.record(observer, state, wifi, &action, result, true)
                .await?;
        }
        Ok(())
    }
}

#[cfg(all(test, debug_assertions))]
#[tokio::test]
async fn restore_simulated_drop_reconnects_but_manual_disconnect_stays_paused() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("wifi.db");
    let db = crate::auth::Accounts::open(&dir.path().join("pug.db"), true).await?;
    let service = Network::simulated(&path, db.pool()).await?;
    service.configure("sim0", true, 1).await.unwrap();
    service.drop_link("sim0").await.unwrap();
    drop(service);

    let service = Network::simulated(&path, db.pool()).await?;
    // Advance the policy deadline without making the test wait for a minute.
    let due = || async {
        let mut policy = history::load(&service.pool, "sim0").await?;
        policy.configure(true, 1, now() - 61);
        history::save(&service.pool, "sim0", &policy, &[]).await?;
        let wifi = service.host.status("sim0").await;
        let mut observers = service.observers.lock().await;
        let observer = observers.cards.entry("sim0".into()).or_default();
        service.check(&wifi, observer).await
    };
    due().await?;
    let wifi = service.host.status("sim0").await;
    assert_eq!(wifi.current.unwrap().ssid, "Pug-Studio");
    let history = service.history(Some("sim0"), 1).await?;
    assert_eq!(history.items[0].reason, "Pug 自动重连");
    assert_eq!(history.items[1].reason, "模拟掉线");
    // Drop the carrier outside the HTTP controls. The worker observes the
    // interruption, reconnects, and stays quiet on subsequent steady samples.
    let super::Host::Simulated(sim) = &service.host else {
        unreachable!()
    };
    sim.drop_link("sim0").await.unwrap();
    due().await?;
    due().await?;
    let mut target = None;
    service
        .change("sim0", &Action::Disconnect, &mut target)
        .await
        .unwrap();
    assert_eq!(target.as_deref(), Some("Pug-Studio"));
    due().await?;
    assert!(service.host.status("sim0").await.current.is_none());
    assert!(history::load(&service.pool, "sim0").await?.policy.paused);
    let logs: Vec<(String, String)> = sqlx::query_as(
        "SELECT action,result FROM history.audit_log WHERE category='network'
         AND actor='系统' AND ip IS NULL AND detail LIKE '%sim0%Pug-Studio%' ORDER BY id",
    )
    .fetch_all(db.pool())
    .await?;
    assert_eq!(
        logs,
        [
            ("自动重连 Wi-Fi".into(), "success".into()),
            ("Wi-Fi 连接中断".into(), "info".into()),
            ("自动重连 Wi-Fi".into(), "success".into()),
        ]
    );
    Ok(())
}
