use anyhow::Result;
use redis::{aio::MultiplexedConnection, AsyncCommands, Client};
use serde::{Deserialize, Serialize};
use tracing::{debug, error, info};

/// Status of an arbitrage opportunity
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum OpportunityStatus {
    Detected,
    Validated,
    Executing,
    Executed,
    Failed,
    Skipped,
}

/// Record of an arbitrage opportunity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpportunityRecord {
    pub id: String,
    pub timestamp: u64,
    pub token_pair: String,
    pub buy_dex: String,
    pub sell_dex: String,
    pub buy_price: f64,
    pub sell_price: f64,

    // Profit breakdown
    pub gross_profit_usd: f64,
    pub gross_profit_percent: f64,
    pub swap_fee_buy: f64,
    pub swap_fee_sell: f64,
    pub slippage_cost: f64,
    pub gas_cost_usd: f64,
    pub total_costs: f64,
    pub net_profit_usd: f64,
    pub net_profit_percent: f64,

    // Execution metadata
    pub status: OpportunityStatus,
    pub trade_amount_usd: f64,
    pub price_impact_percent: f64,
    pub tx_hash: Option<String>,
    pub error_message: Option<String>,
}

impl OpportunityRecord {
    /// Generate unique ID from timestamp and token pair
    pub fn generate_id(timestamp: u64, token_pair: &str) -> String {
        format!("arb:{}:{}", timestamp, token_pair.replace("/", "_"))
    }

    /// Create from ProfitBreakdown
    pub fn from_profit_breakdown(
        breakdown: &crate::detector::api_detector::ProfitBreakdown,
    ) -> Self {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let id = Self::generate_id(timestamp, &breakdown.token_pair);

        Self {
            id,
            timestamp,
            token_pair: breakdown.token_pair.clone(),
            buy_dex: breakdown.buy_dex.clone(),
            sell_dex: breakdown.sell_dex.clone(),
            buy_price: breakdown.buy_price,
            sell_price: breakdown.sell_price,
            gross_profit_usd: breakdown.gross_profit_usd,
            gross_profit_percent: breakdown.gross_profit_percent,
            swap_fee_buy: breakdown.swap_fee_buy,
            swap_fee_sell: breakdown.swap_fee_sell,
            slippage_cost: breakdown.slippage_cost,
            gas_cost_usd: breakdown.gas_cost_usd,
            total_costs: breakdown.total_costs,
            net_profit_usd: breakdown.net_profit_usd,
            net_profit_percent: breakdown.net_profit_percent,
            status: OpportunityStatus::Detected,
            trade_amount_usd: breakdown.trade_amount_usd,
            price_impact_percent: breakdown.price_impact_percent,
            tx_hash: None,
            error_message: None,
        }
    }
}

/// Logger for arbitrage opportunities using Redis
pub struct OpportunityLogger {
    redis_conn: MultiplexedConnection,
    ttl_seconds: u64,
}

impl OpportunityLogger {
    /// Create new logger instance
    pub async fn new(redis_url: &str, ttl_seconds: u64) -> Result<Self> {
        let client = Client::open(redis_url)?;
        let redis_conn = client.get_multiplexed_async_connection().await?;

        info!("OpportunityLogger connected to Redis: {}", redis_url);

        Ok(Self {
            redis_conn,
            ttl_seconds,
        })
    }

    /// Log a new opportunity
    pub async fn log_opportunity(&mut self, record: &OpportunityRecord) -> Result<()> {
        let key = format!("opportunity:{}", record.id);
        let value = serde_json::to_string(record)?;

        // Store in Redis with TTL
        self.redis_conn
            .set_ex(&key, value, self.ttl_seconds)
            .await?;

        // Add to sorted set for time-based queries (score = timestamp)
        self.redis_conn
            .zadd("opportunities:timeline", &key, record.timestamp)
            .await?;

        // Trim timeline to last 7 days
        let seven_days_ago = record.timestamp.saturating_sub(7 * 24 * 60 * 60);
        self.redis_conn
            .zrembyscore("opportunities:timeline", 0, seven_days_ago)
            .await?;

        debug!("Logged opportunity: {} ({:?})", record.id, record.status);
        Ok(())
    }

    /// Update opportunity status
    pub async fn update_status(
        &mut self,
        opportunity_id: &str,
        status: OpportunityStatus,
        tx_hash: Option<String>,
        error_message: Option<String>,
    ) -> Result<()> {
        let key = format!("opportunity:{}", opportunity_id);

        // Get existing record
        let existing: Option<String> = self.redis_conn.get(&key).await?;

        if let Some(json) = existing {
            let mut record: OpportunityRecord = serde_json::from_str(&json)?;
            record.status = status.clone();
            record.tx_hash = tx_hash;
            record.error_message = error_message;

            let updated = serde_json::to_string(&record)?;
            self.redis_conn
                .set_ex(&key, updated, self.ttl_seconds)
                .await?;

            debug!("Updated opportunity {} to {:?}", opportunity_id, status);
        }

        Ok(())
    }

    /// Get recent opportunities (last N)
    pub async fn get_recent_opportunities(&mut self, limit: isize) -> Result<Vec<OpportunityRecord>> {
        // Get last N keys from sorted set (highest scores first)
        let keys: Vec<String> = self
            .redis_conn
            .zrevrange("opportunities:timeline", 0, limit - 1)
            .await?;

        let mut records = Vec::new();

        for key in keys {
            if let Ok(Some(json)) = self.redis_conn.get::<_, Option<String>>(&key).await {
                if let Ok(record) = serde_json::from_str::<OpportunityRecord>(&json) {
                    records.push(record);
                }
            }
        }

        Ok(records)
    }

    /// Get opportunities by status
    pub async fn get_by_status(
        &mut self,
        status: OpportunityStatus,
        limit: isize,
    ) -> Result<Vec<OpportunityRecord>> {
        let all = self.get_recent_opportunities(1000).await?;

        Ok(all
            .into_iter()
            .filter(|r| r.status == status)
            .take(limit as usize)
            .collect())
    }

    /// Get statistics for recent opportunities
    pub async fn get_statistics(&mut self, hours: u64) -> Result<OpportunityStats> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let since = now - (hours * 3600);

        // Get all opportunities in time range
        let keys: Vec<String> = self
            .redis_conn
            .zrangebyscore("opportunities:timeline", since, now)
            .await?;

        let mut total_count = 0;
        let mut executed_count = 0;
        let mut failed_count = 0;
        let mut total_net_profit = 0.0;
        let mut successful_profit = 0.0;

        for key in keys {
            if let Ok(Some(json)) = self.redis_conn.get::<_, Option<String>>(&key).await {
                if let Ok(record) = serde_json::from_str::<OpportunityRecord>(&json) {
                    total_count += 1;
                    total_net_profit += record.net_profit_usd;

                    match record.status {
                        OpportunityStatus::Executed => {
                            executed_count += 1;
                            successful_profit += record.net_profit_usd;
                        }
                        OpportunityStatus::Failed => {
                            failed_count += 1;
                        }
                        _ => {}
                    }
                }
            }
        }

        Ok(OpportunityStats {
            total_detected: total_count,
            total_executed: executed_count,
            total_failed: failed_count,
            total_net_profit_usd: total_net_profit,
            successful_profit_usd: successful_profit,
            time_range_hours: hours,
        })
    }

    /// Clear all opportunities (for testing)
    pub async fn clear_all(&mut self) -> Result<()> {
        // Delete timeline
        self.redis_conn.del("opportunities:timeline").await?;

        info!("Cleared all opportunity records");
        Ok(())
    }
}

/// Statistics for opportunities
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpportunityStats {
    pub total_detected: usize,
    pub total_executed: usize,
    pub total_failed: usize,
    pub total_net_profit_usd: f64,
    pub successful_profit_usd: f64,
    pub time_range_hours: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_id() {
        let id = OpportunityRecord::generate_id(1234567890, "WBNB/CAKE");
        assert_eq!(id, "arb:1234567890:WBNB_CAKE");
    }
}
