pub mod opportunity_logger;

use anyhow::{Context, Result};
use redis::{aio::ConnectionManager, AsyncCommands};
use tracing::{debug, warn};

use crate::utils::types::{ArbitrageOpportunity, ExecutionResult};

pub use opportunity_logger::{OpportunityLogger, OpportunityRecord, OpportunityStatus};

/// Database client for state management
pub struct Database {
    pub client: ConnectionManager,
    pub enabled: bool,
}

impl Database {
    /// Create a new database client
    pub async fn new(redis_url: &str, enabled: bool) -> Result<Self> {
        if !enabled {
            // Create a dummy client
            let client = redis::Client::open("redis://127.0.0.1/")?;
            let conn = ConnectionManager::new(client).await?;
            return Ok(Self { client: conn, enabled: false });
        }

        let client = redis::Client::open(redis_url)
            .context("Failed to create Redis client")?;

        let conn = ConnectionManager::new(client)
            .await
            .context("Failed to connect to Redis")?;

        Ok(Self { client: conn, enabled: true })
    }

    /// Store an arbitrage opportunity
    pub async fn store_opportunity(&mut self, opp: &ArbitrageOpportunity) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }

        let key = format!("opportunity:{}", opp.id);
        let value = serde_json::to_string(opp)?;

        self.client
            .set_ex::<_, _, ()>(&key, value, 3600) // Expire after 1 hour
            .await
            .context("Failed to store opportunity")?;

        // Add to opportunities list
        self.client
            .lpush::<_, _, ()>("opportunities:recent", &opp.id)
            .await?;

        // Keep only last 1000 opportunities
        self.client
            .ltrim::<_, ()>("opportunities:recent", 0, 999)
            .await?;

        debug!("Stored opportunity: {}", opp.id);

        Ok(())
    }

    /// Store an execution result
    pub async fn store_execution(&mut self, result: &ExecutionResult) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }

        let key = format!("execution:{:?}", result.transaction_hash);
        let value = serde_json::to_string(result)?;

        self.client
            .set::<_, _, ()>(&key, value)
            .await
            .context("Failed to store execution result")?;

        // Add to executions list
        self.client
            .lpush::<_, _, ()>("executions:recent", format!("{:?}", result.transaction_hash))
            .await?;

        self.client
            .ltrim::<_, ()>("executions:recent", 0, 999)
            .await?;

        // Update statistics
        if result.success {
            self.client
                .incr::<_, _, ()>("stats:executions:successful", 1)
                .await?;

            let profit_value = result.profit.as_u128().min(i64::MAX as u128) as i64;
            self.client
                .incr::<_, _, ()>("stats:total_profit", profit_value)
                .await?;
        } else {
            self.client
                .incr::<_, _, ()>("stats:executions:failed", 1)
                .await?;
        }

        debug!("Stored execution result: {:?}", result.transaction_hash);

        Ok(())
    }

    /// Get recent opportunities
    pub async fn get_recent_opportunities(&mut self, limit: isize) -> Result<Vec<ArbitrageOpportunity>> {
        if !self.enabled {
            return Ok(Vec::new());
        }

        let ids: Vec<String> = self
            .client
            .lrange("opportunities:recent", 0, limit - 1)
            .await?;

        let mut opportunities = Vec::new();

        for id in ids {
            let key = format!("opportunity:{}", id);
            if let Ok(Some(value)) = self.client.get::<_, Option<String>>(&key).await {
                if let Ok(opp) = serde_json::from_str::<ArbitrageOpportunity>(&value) {
                    opportunities.push(opp);
                }
            }
        }

        Ok(opportunities)
    }

    /// Get statistics
    pub async fn get_stats(&mut self) -> Result<Stats> {
        if !self.enabled {
            return Ok(Stats::default());
        }

        let successful: i64 = self
            .client
            .get("stats:executions:successful")
            .await
            .unwrap_or(0);

        let failed: i64 = self
            .client
            .get("stats:executions:failed")
            .await
            .unwrap_or(0);

        let total_profit: i64 = self
            .client
            .get("stats:total_profit")
            .await
            .unwrap_or(0);

        Ok(Stats {
            successful_executions: successful as u64,
            failed_executions: failed as u64,
            total_profit: total_profit as u128,
        })
    }

    /// Clear all data (for testing)
    #[allow(dead_code)]
    pub async fn clear_all(&mut self) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }

        warn!("Clearing all database data");

        redis::cmd("FLUSHDB")
            .query_async::<_, ()>(&mut self.client)
            .await
            .context("Failed to flush database")?;

        Ok(())
    }

    /// Check connection health
    pub async fn health_check(&mut self) -> Result<bool> {
        if !self.enabled {
            return Ok(true);
        }

        match self.client.get::<_, Option<String>>("health").await {
            Ok(_) => Ok(true),
            Err(e) => {
                warn!("Database health check failed: {}", e);
                Ok(false)
            }
        }
    }
}

/// Statistics from database
#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub successful_executions: u64,
    pub failed_executions: u64,
    pub total_profit: u128,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_database_disabled() {
        let db = Database::new("redis://127.0.0.1/", false).await;
        assert!(db.is_ok());
    }
}
