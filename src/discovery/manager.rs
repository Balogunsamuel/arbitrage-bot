/// Dynamic Token Pair Manager
///
/// Manages the lifecycle of dynamically discovered token pairs:
/// - Adds new pairs up to max limit
/// - Tracks pair performance and liquidity
/// - Removes stale or underperforming pairs
/// - Broadcasts updates to the monitoring system

use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};
use tracing::{info, debug};

use crate::config::TokenPairConfig;

/// Manages dynamic token pairs with scoring and lifecycle
#[allow(dead_code)]
pub struct DynamicPairManager {
    /// Maximum number of dynamic pairs to track
    max_pairs: usize,
    /// Currently active pairs with their scores
    active_pairs: Arc<RwLock<HashMap<String, PairInfo>>>,
    /// Broadcast channel to notify about pair updates
    pair_update_tx: broadcast::Sender<TokenPairConfig>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct PairInfo {
    config: TokenPairConfig,
    liquidity_usd: f64,
    added_timestamp: std::time::SystemTime,
    last_seen_timestamp: std::time::SystemTime,
}

impl DynamicPairManager {
    pub fn new(
        max_pairs: usize,
        pair_update_tx: broadcast::Sender<TokenPairConfig>,
    ) -> Self {
        Self {
            max_pairs,
            active_pairs: Arc::new(RwLock::new(HashMap::new())),
            pair_update_tx,
        }
    }

    /// Add a new pair to the dynamic list
    pub async fn add_pair(
        &self,
        pair: TokenPairConfig,
        liquidity_usd: f64,
    ) -> Result<()> {
        let pair_key = self.get_pair_key(&pair);
        let mut pairs = self.active_pairs.write().await;

        // Check if pair already exists
        if let Some(existing) = pairs.get_mut(&pair_key) {
            // Update liquidity and timestamp
            existing.liquidity_usd = liquidity_usd;
            existing.last_seen_timestamp = std::time::SystemTime::now();
            debug!(
                "Updated existing pair {}: liquidity=${:.2}",
                pair_key, liquidity_usd
            );
            return Ok(());
        }

        // Check if we're at capacity
        if pairs.len() >= self.max_pairs {
            // Find and remove lowest liquidity pair
            if let Some(lowest_key) = self.find_lowest_liquidity_pair(&pairs) {
                let removed_pair = pairs.remove(&lowest_key).unwrap();
                info!(
                    "Removed low-liquidity pair {} (${:.2}) to make room for {} (${:.2})",
                    lowest_key,
                    removed_pair.liquidity_usd,
                    pair_key,
                    liquidity_usd
                );
            }
        }

        // Add new pair
        let pair_info = PairInfo {
            config: pair.clone(),
            liquidity_usd,
            added_timestamp: std::time::SystemTime::now(),
            last_seen_timestamp: std::time::SystemTime::now(),
        };

        pairs.insert(pair_key.clone(), pair_info);
        info!(
            "Added dynamic pair {}: liquidity=${:.2}",
            pair_key, liquidity_usd
        );

        // Broadcast the new pair to monitoring system
        // Ignore error if no receivers
        let _ = self.pair_update_tx.send(pair);

        Ok(())
    }

    /// Remove pairs that haven't been seen recently or have low liquidity
    pub async fn cleanup_stale_pairs(&self) -> Result<()> {
        let mut pairs = self.active_pairs.write().await;
        let now = std::time::SystemTime::now();
        let stale_threshold = std::time::Duration::from_secs(3600); // 1 hour

        let mut to_remove = Vec::new();

        for (key, info) in pairs.iter() {
            // Check if pair hasn't been seen in last hour
            if let Ok(elapsed) = now.duration_since(info.last_seen_timestamp) {
                if elapsed > stale_threshold {
                    to_remove.push(key.clone());
                    debug!(
                        "Marking pair {} as stale (not seen for {}s)",
                        key,
                        elapsed.as_secs()
                    );
                }
            }
        }

        for key in to_remove {
            pairs.remove(&key);
            info!("Removed stale pair {}", key);
        }

        Ok(())
    }

    /// Get the current number of active pairs
    pub async fn active_pair_count(&self) -> usize {
        self.active_pairs.read().await.len()
    }

    /// Get all active pairs
    pub async fn get_active_pairs(&self) -> Vec<TokenPairConfig> {
        self.active_pairs
            .read()
            .await
            .values()
            .map(|info| info.config.clone())
            .collect()
    }

    /// Generate a unique key for a token pair
    fn get_pair_key(&self, pair: &TokenPairConfig) -> String {
        format!("{}/{}", pair.token0.symbol, pair.token1.symbol)
    }

    /// Find the pair with lowest liquidity
    fn find_lowest_liquidity_pair(&self, pairs: &HashMap<String, PairInfo>) -> Option<String> {
        pairs
            .iter()
            .min_by(|a, b| {
                a.1.liquidity_usd
                    .partial_cmp(&b.1.liquidity_usd)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(key, _)| key.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::broadcast;

    #[tokio::test]
    async fn test_add_pair() {
        let (tx, _rx) = broadcast::channel(100);
        let manager = DynamicPairManager::new(3, tx);

        let pair = TokenPairConfig {
            token0: crate::config::TokenConfig {
                symbol: "WBNB".to_string(),
                address: "0xbb4CdB9CBd36B01bD1cBaEBF2De08d9173bc095c".to_string(),
                decimals: 18,
            },
            token1: crate::config::TokenConfig {
                symbol: "TEST".to_string(),
                address: "0x1234567890123456789012345678901234567890".to_string(),
                decimals: 18,
            },
        };

        manager.add_pair(pair, 100000.0).await.unwrap();
        assert_eq!(manager.active_pair_count().await, 1);
    }

    #[tokio::test]
    async fn test_max_pairs_limit() {
        let (tx, _rx) = broadcast::channel(100);
        let manager = DynamicPairManager::new(2, tx);

        for i in 0..3 {
            let pair = TokenPairConfig {
                token0: crate::config::TokenConfig {
                    symbol: "WBNB".to_string(),
                    address: "0xbb4CdB9CBd36B01bD1cBaEBF2De08d9173bc095c".to_string(),
                    decimals: 18,
                },
                token1: crate::config::TokenConfig {
                    symbol: format!("TEST{}", i),
                    address: format!("0x{:040}", i),
                    decimals: 18,
                },
            };

            manager.add_pair(pair, 100000.0 + (i as f64 * 10000.0)).await.unwrap();
        }

        // Should only have 2 pairs (max limit)
        assert_eq!(manager.active_pair_count().await, 2);
    }
}
