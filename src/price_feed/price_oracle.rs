use anyhow::Result;
use ethers::types::Address;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

use super::dexscreener::DexScreenerClient;
use super::oneinch::OneInchClient;
use super::types::PriceFeedError;

/// Price oracle for fetching real-time prices of native tokens (BNB, ETH, etc.)
pub struct PriceOracle {
    dexscreener: DexScreenerClient,
    oneinch: OneInchClient,
    // Cache for BNB/native token prices
    bnb_price_cache: Arc<RwLock<Option<(f64, u64)>>>, // (price, timestamp)
    cache_ttl_seconds: u64,
}

impl PriceOracle {
    pub fn new(oneinch_api_keys: Vec<String>, cache_ttl_seconds: u64) -> Self {
        Self {
            dexscreener: DexScreenerClient::new(),
            oneinch: OneInchClient::new(oneinch_api_keys),
            bnb_price_cache: Arc::new(RwLock::new(None)),
            cache_ttl_seconds,
        }
    }

    /// Get current BNB price in USD
    pub async fn get_bnb_price_usd(&self) -> Result<f64, PriceFeedError> {
        // Check cache first
        {
            let cache = self.bnb_price_cache.read().await;
            if let Some((price, timestamp)) = *cache {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs();

                if now >= timestamp && now - timestamp < self.cache_ttl_seconds {
                    debug!("BNB price cache hit: ${:.2}", price);
                    return Ok(price);
                }
            }
        }

        // Fetch fresh price
        info!("Fetching fresh BNB price from DexScreener...");

        // WBNB address on BSC
        let wbnb: Address = "0xbb4CdB9CBd36B01bD1cBaEBF2De08d9173bc095c"
            .parse()
            .map_err(|e| PriceFeedError::ParseError(format!("{}", e)))?;

        // Try DexScreener first (provides per-DEX prices)
        match self.dexscreener.get_token_prices(wbnb).await {
            Ok(price_info) => {
                let price = price_info.average_price;
                if price > 0.0 && price < 10000.0 {
                    // Sanity check
                    info!("✓ BNB price from DexScreener: ${:.2}", price);
                    self.update_cache(price).await;
                    return Ok(price);
                }
            }
            Err(e) => {
                warn!("DexScreener failed for BNB price: {}", e);
            }
        }

        // Fallback to 1inch
        warn!("Falling back to 1inch for BNB price...");
        let usdt: Address = "0x55d398326f99059fF775485246999027B3197955"
            .parse()
            .map_err(|e| PriceFeedError::ParseError(format!("{}", e)))?;

        let amount = "1000000000000000000"; // 1 WBNB

        match self.oneinch.get_token_prices(wbnb, usdt, amount).await {
            Ok(price_info) => {
                let price = price_info.average_price;
                if price > 0.0 && price < 10000.0 {
                    info!("✓ BNB price from 1inch: ${:.2}", price);
                    self.update_cache(price).await;
                    return Ok(price);
                }
            }
            Err(e) => {
                warn!("1inch also failed for BNB price: {}", e);
            }
        }

        // Last resort: return cached value even if stale
        {
            let cache = self.bnb_price_cache.read().await;
            if let Some((price, _)) = *cache {
                warn!("Using stale BNB price from cache: ${:.2}", price);
                return Ok(price);
            }
        }

        // If all else fails, return a reasonable default
        warn!("All BNB price sources failed, using fallback: $600");
        Ok(600.0)
    }

    /// Update BNB price cache
    async fn update_cache(&self, price: f64) {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let mut cache = self.bnb_price_cache.write().await;
        *cache = Some((price, timestamp));
        debug!("BNB price cache updated: ${:.2}", price);
    }

    /// Get price for any token in USD
    pub async fn get_token_price_usd(&self, token_address: Address) -> Result<f64, PriceFeedError> {
        // Try DexScreener first for most accurate price
        match self.dexscreener.get_token_prices(token_address).await {
            Ok(price_info) => {
                if price_info.average_price > 0.0 {
                    return Ok(price_info.average_price);
                }
            }
            Err(e) => {
                debug!("DexScreener failed for {:?}: {}", token_address, e);
            }
        }

        // Fallback to 1inch
        let usdt: Address = "0x55d398326f99059fF775485246999027B3197955"
            .parse()
            .map_err(|e| PriceFeedError::ParseError(format!("{}", e)))?;

        let amount = "1000000000000000000"; // 1 token

        match self.oneinch.get_token_prices(token_address, usdt, amount).await {
            Ok(price_info) => Ok(price_info.average_price),
            Err(e) => Err(e),
        }
    }

    /// Clear all caches
    pub async fn clear_cache(&self) {
        let mut cache = self.bnb_price_cache.write().await;
        *cache = None;
        info!("Price oracle cache cleared");
    }
}
