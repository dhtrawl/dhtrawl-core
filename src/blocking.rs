use crate::protocol::id::Id;
use sqlx::PgPool;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const BLOCKED_TORRENTS_KEY: &str = "blocked_torrents";

struct Inner {
    loaded: bool,
    blocked: HashSet<Id>,
    dirty: HashSet<Id>,
    last_flushed_at: Instant,
    max_buffer_size: usize,
    max_flush_wait: Duration,
}

pub struct BlockingManager {
    pool: PgPool,
    inner: Mutex<Inner>,
}

impl BlockingManager {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            inner: Mutex::new(Inner {
                loaded: false,
                blocked: HashSet::new(),
                dirty: HashSet::new(),
                last_flushed_at: Instant::now(),
                max_buffer_size: 10_000,
                max_flush_wait: Duration::from_secs(5 * 60),
            }),
        }
    }

    async fn load_locked(&self, inner: &mut Inner) {
        if inner.loaded {
            return;
        }
        let value: Option<String> =
            match sqlx::query_scalar("SELECT value FROM key_values WHERE key = $1")
                .bind(BLOCKED_TORRENTS_KEY)
                .fetch_optional(&self.pool)
                .await
            {
                Ok(v) => v,
                Err(err) => {
                    tracing::warn!(error = %err, "failed to load blocked torrents");
                    None
                }
            };
        if let Some(value) = value {
            for line in value.lines() {
                if let Ok(id) = line.parse::<Id>() {
                    inner.blocked.insert(id);
                }
            }
        }
        inner.loaded = true;
    }

    fn should_flush(inner: &Inner) -> bool {
        !inner.dirty.is_empty()
            && (inner.dirty.len() >= inner.max_buffer_size
                || inner.last_flushed_at.elapsed() >= inner.max_flush_wait)
    }

    async fn flush_locked(&self, inner: &mut Inner) -> Result<(), sqlx::Error> {
        if inner.dirty.is_empty() {
            return Ok(());
        }
        let mut dirty: Vec<Id> = inner.dirty.drain().collect();
        dirty.sort();
        let hash_bytes: Vec<Vec<u8>> = dirty.iter().map(|id| id.0.to_vec()).collect();
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM torrents WHERE info_hash = ANY($1)")
            .bind(&hash_bytes)
            .execute(&mut *tx)
            .await?;
        let mut all: Vec<Id> = inner.blocked.iter().copied().collect();
        for id in &dirty {
            if !all.contains(id) {
                all.push(*id);
            }
        }
        all.sort();
        let value = all
            .iter()
            .map(|id| id.to_hex())
            .collect::<Vec<_>>()
            .join("\n");
        sqlx::query(
            "INSERT INTO key_values (key, value, created_at, updated_at) VALUES ($1, $2, now(), now())
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
        )
        .bind(BLOCKED_TORRENTS_KEY)
        .bind(value)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        for id in dirty {
            inner.blocked.insert(id);
        }
        inner.last_flushed_at = Instant::now();
        Ok(())
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub fn clone_for_task(&self) -> BlockingManager {
        BlockingManager::new(self.pool.clone())
    }

    pub async fn filter(&self, hashes: &[Id]) -> Result<Vec<Id>, sqlx::Error> {
        let mut inner = self.inner.lock().await;
        self.load_locked(&mut inner).await;
        if Self::should_flush(&inner) {
            if let Err(err) = self.flush_locked(&mut inner).await {
                tracing::warn!(error = %err, "failed to flush blocking manager");
            }
        }
        Ok(hashes
            .iter()
            .copied()
            .filter(|id| !inner.blocked.contains(id))
            .collect())
    }

    pub async fn block(&self, hashes: &[Id], flush: bool) -> Result<(), sqlx::Error> {
        let mut inner = self.inner.lock().await;
        self.load_locked(&mut inner).await;
        for hash in hashes {
            if !inner.blocked.contains(hash) {
                inner.dirty.insert(*hash);
            }
        }
        if flush || Self::should_flush(&inner) {
            self.flush_locked(&mut inner).await?;
        }
        Ok(())
    }

    pub async fn flush(&self) -> Result<(), sqlx::Error> {
        let mut inner = self.inner.lock().await;
        self.flush_locked(&mut inner).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn filter_uses_in_memory_blocked_set_without_db_when_loaded() {
        let manager = BlockingManager {
            pool: sqlx::postgres::PgPoolOptions::new()
                .connect_lazy("postgres://localhost/none")
                .unwrap(),
            inner: Mutex::new(Inner {
                loaded: true,
                blocked: [Id([1; 20]), Id([2; 20])].into_iter().collect(),
                dirty: HashSet::new(),
                last_flushed_at: Instant::now(),
                max_buffer_size: 10_000,
                max_flush_wait: Duration::from_secs(300),
            }),
        };
        let hashes = [Id([1; 20]), Id([3; 20]), Id([2; 20])];
        let filtered = manager.filter(&hashes).await.unwrap();
        assert_eq!(filtered, vec![Id([3; 20])]);
    }
}
