use anyhow::Result;
use ethers::types::{Address, U256};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};

use super::oneinch::OneInchClient;
use super::openocean::OpenOceanClient;
use super::types::{DexPrice, PriceFeedError, TokenPriceInfo, TokenPricesMap};

/// Aggregates prices from multiple API sources (1inch, OpenOcean)
pub struct PriceAggregator {
    oneinch_client: OneInchClient,
    openocean_client: OpenOceanClient,
    price_cache: Arc<RwLock<TokenPricesMap>>,
    cache_ttl_seconds: u64,
}

impl PriceAggregator {
    pub fn new(
        oneinch_api_keys: Vec<String>,
        openocean_api_key: String,
        openocean_api_url: String,
        cache_ttl_seconds: u64,
    ) -> Self {
        Self {
            oneinch_client: OneInchClient::new(oneinch_api_keys),
            openocean_client: OpenOceanClient::new(openocean_api_key, openocean_api_url),
            price_cache: Arc::new(RwLock::new(HashMap::new())),
            cache_ttl_seconds,
        }
    }

    /// Get prices for multiple token pairs from all sources
    pub async fn get_prices_for_tokens(
        &self,
        token_pairs: Vec<(Address, Address)>, // (token, quote_token) pairs
        amount_in: U256,
    ) -> Result<TokenPricesMap> {
        let mut results = HashMap::new();
        let amount_str = amount_in.to_string();

        for (token, quote_token) in token_pairs {
            // Check cache first
            if let Some(cached) = self.get_from_cache(token).await {
                results.insert(token, cached);
                continue;
            }

            // Fetch from both APIs in parallel
            let oneinch_fut = self
                .oneinch_client
                .get_token_prices(token, quote_token, &amount_str);
            let openocean_fut = self
                .openocean_client
                .get_token_prices(token, quote_token, &amount_str);

            // Try both, prefer the one that succeeds first
            match tokio::try_join!(oneinch_fut, openocean_fut) {
                Ok((oneinch_result, openocean_result)) => {
                    // Merge results from both sources
                    let merged = self.merge_price_info(oneinch_result, openocean_result);
                    self.update_cache(token, merged.clone()).await;
                    results.insert(token, merged);
                }
                Err(e) => {
                    warn!("Failed to fetch prices for token {:?}: {}", token, e);
                    // Try individual sources as fallback
                    if let Ok(price_info) = self.fetch_from_any_source(token, quote_token, &amount_str).await {
                        self.update_cache(token, price_info.clone()).await;
                        results.insert(token, price_info);
                    }
                }
            }
        }

        Ok(results)
    }

    /// Get price for a single token across all DEXes
    pub async fn get_token_price(
        &self,
        token: Address,
        quote_token: Address,
        amount_in: U256,
    ) -> Result<TokenPriceInfo, PriceFeedError> {
        // Check cache
        if let Some(cached) = self.get_from_cache(token).await {
            return Ok(cached);
        }

        let amount_str = amount_in.to_string();

        // Try both APIs in parallel
        let oneinch_fut = self
            .oneinch_client
            .get_token_prices(token, quote_token, &amount_str);
        let openocean_fut = self
            .openocean_client
            .get_token_prices(token, quote_token, &amount_str);

        match tokio::try_join!(oneinch_fut, openocean_fut) {
            Ok((oneinch_result, openocean_result)) => {
                let merged = self.merge_price_info(oneinch_result, openocean_result);
                self.update_cache(token, merged.clone()).await;
                Ok(merged)
            }
            Err(_) => {
                // Fallback to any available source
                let result = self.fetch_from_any_source(token, quote_token, &amount_str).await?;
                self.update_cache(token, result.clone()).await;
                Ok(result)
            }
        }
    }

    /// Fetch from any available source (fallback mechanism)
    async fn fetch_from_any_source(
        &self,
        token: Address,
        quote_token: Address,
        amount_str: &str,
    ) -> Result<TokenPriceInfo, PriceFeedError> {
        // Try 1inch first
        if let Ok(price_info) = self
            .oneinch_client
            .get_token_prices(token, quote_token, amount_str)
            .await
        {
            return Ok(price_info);
        }

        // Try OpenOcean
        if let Ok(price_info) = self
            .openocean_client
            .get_token_prices(token, quote_token, amount_str)
            .await
        {
            return Ok(price_info);
        }

        Err(PriceFeedError::NoPriceData(format!("{:?}", token)))
    }

    /// Merge price information from multiple sources
    fn merge_price_info(
        &self,
        oneinch: TokenPriceInfo,
        openocean: TokenPriceInfo,
    ) -> TokenPriceInfo {
        let mut all_dex_prices = Vec::new();

        // Add prices from both sources
        all_dex_prices.extend(oneinch.dex_prices);
        all_dex_prices.extend(openocean.dex_prices);

        // Calculate aggregate statistics
        let prices: Vec<f64> = all_dex_prices.iter().map(|d| d.price).collect();

        let average_price = if !prices.is_empty() {
            prices.iter().sum::<f64>() / prices.len() as f64
        } else {
            0.0
        };

        let max_price = prices
            .iter()
            .max_by(|a, b| a.partial_cmp(b).unwrap())
            .copied()
            .unwrap_or(0.0);

        let min_price = prices
            .iter()
            .min_by(|a, b| a.partial_cmp(b).unwrap())
            .copied()
            .unwrap_or(0.0);

        let price_spread_percent = if min_price > 0.0 {
            ((max_price - min_price) / min_price) * 100.0
        } else {
            0.0
        };

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        TokenPriceInfo {
            token_address: oneinch.token_address,
            symbol: oneinch.symbol,
            dex_prices: all_dex_prices,
            average_price,
            max_price,
            min_price,
            price_spread_percent,
            fetched_at: timestamp,
        }
    }

    /// Check cache for recent price data
    async fn get_from_cache(&self, token: Address) -> Option<TokenPriceInfo> {
        let cache = self.price_cache.read().await;
        if let Some(price_info) = cache.get(&token) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();

            // Check if cache is still valid
            if now >= price_info.fetched_at && now - price_info.fetched_at < self.cache_ttl_seconds {
                debug!("Cache hit for token {:?}", token);
                return Some(price_info.clone());
            }
        }
        None
    }

    /// Update cache with new price data
    async fn update_cache(&self, token: Address, price_info: TokenPriceInfo) {
        let mut cache = self.price_cache.write().await;
        cache.insert(token, price_info);
    }

    /// Clear cache
    pub async fn clear_cache(&self) {
        let mut cache = self.price_cache.write().await;
        cache.clear();
        info!("Price cache cleared");
    }

    /// Get cache statistics
    pub async fn get_cache_stats(&self) -> (usize, usize) {
        let cache = self.price_cache.read().await;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let total = cache.len();
        let valid = cache
            .values()
            .filter(|info| now - info.fetched_at < self.cache_ttl_seconds)
            .count();

        (total, valid)
    }

    /// Calculate potential arbitrage profit between DEXes
    pub fn calculate_arbitrage_profit(
        &self,
        price_info: &TokenPriceInfo,
        amount_in: U256,
    ) -> Option<(String, String, f64, f64)> {
        if let (Some(buy_dex), Some(sell_dex)) = (price_info.get_buy_dex(), price_info.get_sell_dex()) {
            if buy_dex.price >= sell_dex.price {
                return None; // No arbitrage opportunity
            }

            // Calculate profit
            let amount_f64 = amount_in.as_u128() as f64;
            let tokens_bought = amount_f64 / buy_dex.price;
            let usd_from_sell = tokens_bought * sell_dex.price;
            let profit_usd = usd_from_sell - amount_f64;
            let profit_percent = (profit_usd / amount_f64) * 100.0;

            return Some((
                buy_dex.dex_name.clone(),
                sell_dex.dex_name.clone(),
                profit_usd,
                profit_percent,
            ));
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_price_info() {
        // Test merging logic
    }
}
