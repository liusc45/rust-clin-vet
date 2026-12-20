use std::sync::Arc;

use sqlx::MySqlPool;
use tokio::sync::Mutex;

use crate::error::RepoError;

/// Default Hibernate 6 pooled sequence block size (`allocationSize = 50`).
pub const ALLOCATION_SIZE: i64 = 50;

/// Closed set of Hibernate 6 sequence tables (prevents arbitrary SQL identifier interpolation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceTable {
    Duenio,
    Mascota,
}

impl SequenceTable {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duenio => "duenio_seq",
            Self::Mascota => "mascota_seq",
        }
    }
}

/// A claimed ID range `[next_id, hi]` together with the value to persist back to `next_val`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceBlock {
    pub next_id: i64,
    pub hi: i64,
    pub next_db_val: i64,
}

impl SequenceBlock {
    /// Take the next ID from this in-memory block, returning `None` when exhausted.
    pub fn take(&mut self) -> Option<i64> {
        if self.next_id <= self.hi {
            let id = self.next_id;
            self.next_id += 1;
            Some(id)
        } else {
            None
        }
    }
}

/// Compute the block `[lo, hi]` and updated `next_val` from the locked DB value `current`.
///
/// Mirrors Hibernate 6 `PooledOptimizer` (`allocationSize = 50`):
/// - `next_val` stores the **upper bound (hi)** of the next block to claim.
/// - On a freshly created table (`current == 1`), Hibernate reads `1`, advances DB `next_val`
///   to `1 + 50 = 51`, and returns ID `1` (`[1, 1]`). The next block reads `51`, advances DB
///   to `101`, and grants `[2, 51]`.
/// - For any `current > 1`, the claimed block is `[max(1, current - 49), current]` and DB
///   `next_val` is updated to `current + 50`.
///
/// This is bidirectional-rollback safe with Java/Hibernate 6: after any update, every future
/// Java block starts strictly above every ID already issued by Rust. Never increments by 1.
pub fn compute_block(current: i64) -> Result<SequenceBlock, RepoError> {
    if current < 1 {
        return Err(RepoError::Database(format!(
            "invalid sequence value {current}: expected >= 1"
        )));
    }
    let next_db_val = current
        .checked_add(ALLOCATION_SIZE)
        .ok_or_else(|| RepoError::Database("sequence overflow".to_string()))?;
    let lo = if current == 1 {
        1
    } else {
        (current - ALLOCATION_SIZE + 1).max(1)
    };
    Ok(SequenceBlock {
        next_id: lo,
        hi: current,
        next_db_val,
    })
}

/// In-memory pooled sequence allocator backed by a dedicated MySQL transaction.
#[derive(Clone)]
pub struct PooledSequenceAllocator {
    table: SequenceTable,
    block: Arc<Mutex<Option<SequenceBlock>>>,
}

impl PooledSequenceAllocator {
    pub fn new(table: SequenceTable) -> Self {
        Self {
            table,
            block: Arc::new(Mutex::new(None)),
        }
    }

    /// Allocate the next ID using an in-memory block refilled in its own transaction.
    ///
    /// Using a dedicated transaction matches Hibernate 6: rolled-back writes still consume IDs.
    pub async fn next_id(&self, pool: &MySqlPool) -> Result<i64, RepoError> {
        let mut guard = self.block.lock().await;
        if let Some(ref mut current_block) = *guard {
            if let Some(id) = current_block.take() {
                return Ok(id);
            }
        }

        let mut fresh = self.claim_block(pool).await?;
        let id = fresh
            .take()
            .ok_or_else(|| RepoError::Database("claimed empty sequence block".to_string()))?;
        *guard = Some(fresh);
        Ok(id)
    }

    async fn claim_block(&self, pool: &MySqlPool) -> Result<SequenceBlock, RepoError> {
        let table = self.table.as_str();
        let select_sql = format!("SELECT next_val FROM {table} LIMIT 1 FOR UPDATE");
        let update_sql = format!("UPDATE {table} SET next_val = ? WHERE next_val = ?");

        let mut tx = pool
            .begin()
            .await
            .map_err(|e| RepoError::Database(e.to_string()))?;

        let current: i64 = sqlx::query_scalar(&select_sql)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| RepoError::Database(format!("failed to read {table}: {e}")))?;

        let block = compute_block(current)?;

        let result = sqlx::query(&update_sql)
            .bind(block.next_db_val)
            .bind(current)
            .execute(&mut *tx)
            .await
            .map_err(|e| RepoError::Database(format!("failed to update {table}: {e}")))?;

        if result.rows_affected() != 1 {
            return Err(RepoError::Database(format!(
                "concurrent update conflict on {table}: expected 1 row updated, got {}",
                result.rows_affected()
            )));
        }

        tx.commit()
            .await
            .map_err(|e| RepoError::Database(e.to_string()))?;

        Ok(block)
    }
}
