use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::debug;

use crate::utils::types::ArbitrageOpportunity;

/// Deduplication cache for arbitrage opportunities
/// Prevents executing the same opportunity multiple times
#[derive(Clone)]
pub struct OpportunityDeduplicator {
    cache: Arc<RwLock<HashMap<String, CacheEntry>>>,
    ttl: Duration,
}

struct CacheEntry {
    inserted_at: Instant,
    execution_count: u32,
}

impl OpportunityDeduplicator {
    /// Create a new deduplicator with a time-to-live for cache entries
    ///
    /// # Arguments
    /// * `ttl_seconds` - How long to remember an opportunity ID (prevents re-execution)
    pub fn new(ttl_seconds: u64) -> Self {
        Self {
            cache: Arc::new(RwLock::new(HashMap::new())),
            ttl: Duration::from_secs(ttl_seconds),
        }
    }

    /// Check if an opportunity should be executed (not a duplicate)
    ///
    /// Returns true if the opportunity is new or has expired from cache
    pub async fn should_execute(&self, opportunity: &ArbitrageOpportunity) -> bool {
        let mut cache = self.cache.write().await;

        // Clean expired entries periodically
        self.clean_expired(&mut cache);

        // Check if this opportunity ID exists in cache
        if let Some(entry) = cache.get_mut(&opportunity.id) {
            // Already seen recently - increment count and reject
            entry.execution_count += 1;
            debug!(
                "Duplicate opportunity detected: {} (seen {} times)",
                opportunity.id, entry.execution_count
            );
            false
        } else {
            // New opportunity - add to cache
            cache.insert(
                opportunity.id.clone(),
                CacheEntry {
                    inserted_at: Instant::now(),
                    execution_count: 1,
                },
            );
            true
        }
    }

    /// Clean expired entries from cache
    fn clean_expired(&self, cache: &mut HashMap<String, CacheEntry>) {
        let now = Instant::now();
        cache.retain(|_, entry| now.duration_since(entry.inserted_at) < self.ttl);
    }

    /// Manually remove an opportunity from cache (e.g., after failed execution)
    pub async fn remove(&self, opportunity_id: &str) {
        let mut cache = self.cache.write().await;
        cache.remove(opportunity_id);
    }

    /// Get cache statistics
    pub async fn stats(&self) -> DedupStats {
        let cache = self.cache.read().await;
        let total_entries = cache.len();
        let total_seen: u32 = cache.values().map(|e| e.execution_count).sum();

        DedupStats {
            cached_opportunities: total_entries,
            total_attempts_blocked: total_seen - total_entries as u32,
        }
    }

    /// Clear all cache entries
    #[allow(dead_code)]
    pub async fn clear(&self) {
        let mut cache = self.cache.write().await;
        cache.clear();
    }
}

#[derive(Debug, Clone)]
pub struct DedupStats {
    pub cached_opportunities: usize,
    pub total_attempts_blocked: u32,
}
