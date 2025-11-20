use anyhow::Result;
use ethers::types::Address;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, error, warn};

use super::types::{DexPrice, PriceFeedError, TokenPriceInfo};

const DEXSCREENER_API_BASE: &str = "https://api.dexscreener.com/latest/dex";
const DEXSCREENER_TOKENS_API: &str = "https://api.dexscreener.com/tokens/v1";

/// DexScreener API client - provides per-DEX prices
pub struct DexScreenerClient {
    client: Client,
}

#[derive(Debug, Deserialize, Serialize)]
struct DexScreenerResponse {
    #[serde(rename = "schemaVersion")]
    schema_version: Option<String>,
    #[serde(default)]
    pairs: Option<Vec<DexScreenerPair>>,
}

// Alternative response format for v1 API (just array of pairs)
type DexScreenerV1Response = Vec<DexScreenerPair>;

#[derive(Debug, Deserialize, Serialize, Clone)]
struct DexScreenerPair {
    #[serde(rename = "chainId")]
    chain_id: String,
    #[serde(rename = "dexId")]
    dex_id: String,
    url: String,
    #[serde(rename = "pairAddress")]
    pair_address: String,
    #[serde(rename = "baseToken")]
    base_token: DexScreenerToken,
    #[serde(rename = "quoteToken")]
    quote_token: DexScreenerToken,
    #[serde(rename = "priceNative")]
    price_native: String,
    #[serde(rename = "priceUsd")]
    price_usd: Option<String>,
    #[serde(default)]
    liquidity: Option<DexScreenerLiquidity>,
    #[serde(default)]
    volume: Option<DexScreenerVolume>,
    #[serde(rename = "priceChange")]
    price_change: Option<DexScreenerPriceChange>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct DexScreenerToken {
    address: String,
    name: String,
    symbol: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct DexScreenerLiquidity {
    usd: Option<f64>,
    base: Option<f64>,
    quote: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct DexScreenerVolume {
    #[serde(rename = "h24")]
    h24: Option<f64>,
    #[serde(rename = "h6")]
    h6: Option<f64>,
    #[serde(rename = "h1")]
    h1: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
struct DexScreenerPriceChange {
    #[serde(rename = "h24")]
    h24: Option<f64>,
    #[serde(rename = "h6")]
    h6: Option<f64>,
    #[serde(rename = "h1")]
    h1: Option<f64>,
}

impl DexScreenerClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent("Mozilla/5.0") // DexScreener may require a user agent
            .build()
            .expect("Failed to build HTTP client");

        Self { client }
    }

    /// Get token prices across all DEXes for a specific token address
    pub async fn get_token_prices(
        &self,
        token_address: Address,
    ) -> Result<TokenPriceInfo, PriceFeedError> {
        // Remove 0x prefix from address for DexScreener API
        let address_str = format!("{:?}", token_address);
        let clean_address = address_str.trim_start_matches("0x");

        // Use the correct v1 tokens API endpoint with chain ID
        let url = format!(
            "{}/bsc/{}",
            DEXSCREENER_TOKENS_API,
            clean_address
        );

        debug!("Fetching DexScreener prices for: {:?}", token_address);

        let response = self.client.get(&url).send().await?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();

            if status.as_u16() == 429 {
                return Err(PriceFeedError::RateLimitExceeded);
            }

            error!("DexScreener API error ({}): {}", status, error_text);
            return Err(PriceFeedError::ApiError(format!(
                "Status {}: {}",
                status, error_text
            )));
        }

        // Try parsing as v1 API response (direct array of pairs)
        let pairs: Vec<DexScreenerPair> = match response.json::<DexScreenerV1Response>().await {
            Ok(pairs) if !pairs.is_empty() => pairs,
            Ok(_) | Err(_) => {
                // If empty or failed, return error
                return Err(PriceFeedError::NoPriceData(format!(
                    "No pairs found for {:?}",
                    token_address
                )));
            }
        };

        // Extract prices from each DEX
        let mut dex_prices = Vec::new();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        for pair in &pairs {
            // Parse price (use USD price if available, otherwise native price)
            let price = if let Some(price_usd_str) = &pair.price_usd {
                price_usd_str.parse::<f64>().unwrap_or(0.0)
            } else {
                pair.price_native.parse::<f64>().unwrap_or(0.0)
            };

            // Skip if price is invalid
            if price <= 0.0 || price.is_nan() || price.is_infinite() {
                continue;
            }

            // Map DexScreener dexId to friendly names
            let dex_name = map_dex_id(&pair.dex_id);

            dex_prices.push(DexPrice {
                dex_name,
                price,
                liquidity_usd: pair.liquidity.as_ref().and_then(|l| l.usd),
                volume_24h_usd: pair.volume.as_ref().and_then(|v| v.h24),
                timestamp,
            });
        }

        if dex_prices.is_empty() {
            return Err(PriceFeedError::NoPriceData(format!(
                "No valid prices for {:?}",
                token_address
            )));
        }

        // Calculate aggregate statistics
        let prices: Vec<f64> = dex_prices.iter().map(|d| d.price).collect();
        let average_price = prices.iter().sum::<f64>() / prices.len() as f64;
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

        // Get symbol from first pair
        let symbol = pairs
            .first()
            .map(|p| p.base_token.symbol.clone())
            .unwrap_or_else(|| "UNKNOWN".to_string());

        Ok(TokenPriceInfo {
            token_address,
            symbol,
            dex_prices,
            average_price,
            max_price,
            min_price,
            price_spread_percent,
            fetched_at: timestamp,
        })
    }

    /// Get pair prices for a specific token pair (e.g., CAKE/WBNB) across all DEXes
    /// This uses the search endpoint which works better for WBNB pairs
    pub async fn get_pair_prices(
        &self,
        token0_address: Address,
        token1_address: Address,
    ) -> Result<(TokenPriceInfo, TokenPriceInfo), PriceFeedError> {
        // Format addresses with 0x prefix for API and comparison
        let token0_str = format!("{:?}", token0_address);
        let token1_str = format!("{:?}", token1_address);

        // Remove 0x prefix ONLY for API URL (DexScreener API doesn't want 0x)
        let token0_clean = token0_str.trim_start_matches("0x");
        let token1_clean = token1_str.trim_start_matches("0x");

        // Use pairs search endpoint: /latest/dex/search?q=TOKEN0%20TOKEN1
        let url = format!(
            "{}/search?q={}%20{}",
            DEXSCREENER_API_BASE, token0_clean, token1_clean
        );

        debug!("Fetching pair prices: {:?} / {:?}", token0_address, token1_address);

        let response = self.client.get(&url).send().await?;

        if !response.status().is_success() {
            let status = response.status();
            if status.as_u16() == 429 {
                return Err(PriceFeedError::RateLimitExceeded);
            }
            return Err(PriceFeedError::ApiError(format!("Status {}", status)));
        }

        // Parse response
        let api_response: DexScreenerResponse = response.json().await?;
        let pairs = api_response.pairs.unwrap_or_default();

        if pairs.is_empty() {
            return Err(PriceFeedError::NoPriceData(format!(
                "No pairs found for {:?}/{:?}",
                token0_address, token1_address
            )));
        }

        // Extract per-DEX prices - separate by which token is the base
        // For WBNB/ATOM: some pairs have WBNB as base, some have ATOM as base
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let mut token0_prices = Vec::new();
        let mut token1_prices = Vec::new();

        for pair in &pairs {
            // Only include BSC pairs
            if pair.chain_id != "bsc" {
                continue;
            }

            // Parse USD price (this is the base token's price in USD)
            let price_usd: f64 = pair
                .price_usd
                .as_ref()
                .and_then(|p| p.parse().ok())
                .unwrap_or(0.0);

            if price_usd <= 0.0 {
                continue;
            }

            let liquidity_usd = pair
                .liquidity
                .as_ref()
                .and_then(|l| l.usd);

            let volume_24h_usd = pair
                .volume
                .as_ref()
                .and_then(|v| v.h24);

            let dex_price = DexPrice {
                dex_name: pair.dex_id.clone(),
                price: price_usd,
                liquidity_usd,
                volume_24h_usd,
                timestamp,
            };

            // Check which token is the base token in this pair
            let is_token0_base = pair.base_token.address.to_lowercase() == token0_str.to_lowercase();
            let is_token1_base = pair.base_token.address.to_lowercase() == token1_str.to_lowercase();

            if is_token0_base {
                // This pair has token0 as base, so priceUsd is token0's price
                token0_prices.push(dex_price);
            } else if is_token1_base {
                // This pair has token1 as base, so priceUsd is token1's price
                token1_prices.push(dex_price);
            }
        }

        //  We only need ONE token to have multiple DEX prices for arbitrage
        // Prefer token0 (usually WBNB in your config)
        if !token0_prices.is_empty() && token0_prices.len() >= 2 {
            // We have enough token0 prices - use those for arbitrage
            let token0_info = self.create_token_price_info(token0_address, token0_prices, timestamp);
            // Create dummy token1_info (won't be used for arbitrage)
            let token1_info = self.create_token_price_info(token1_address, vec![], timestamp);
            Ok((token0_info, token1_info))
        } else if !token1_prices.is_empty() && token1_prices.len() >= 2 {
            // Token0 doesn't have enough prices, try token1
            let token1_info = self.create_token_price_info(token1_address, token1_prices, timestamp);
            // Create dummy token0_info
            let token0_info = self.create_token_price_info(token0_address, vec![], timestamp);
            Ok((token0_info, token1_info))
        } else {
            return Err(PriceFeedError::NoPriceData(format!(
                "Insufficient price data: token0={} pairs, token1={} pairs (need >=2 for arbitrage)",
                token0_prices.len(),
                token1_prices.len()
            )));
        }
    }

    /// Helper to create TokenPriceInfo from DEX prices
    fn create_token_price_info(
        &self,
        token_address: Address,
        dex_prices: Vec<DexPrice>,
        timestamp: u64,
    ) -> TokenPriceInfo {
        let prices: Vec<f64> = dex_prices.iter().map(|d| d.price).collect();
        let average_price = prices.iter().sum::<f64>() / prices.len() as f64;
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

        TokenPriceInfo {
            token_address,
            symbol: "".to_string(), // Will be filled by caller
            dex_prices,
            average_price,
            max_price,
            min_price,
            price_spread_percent,
            fetched_at: timestamp,
        }
    }

    /// Get prices for multiple tokens in parallel
    pub async fn get_multiple_token_prices(
        &self,
        token_addresses: Vec<Address>,
    ) -> Result<HashMap<Address, TokenPriceInfo>, PriceFeedError> {
        let mut results = HashMap::new();

        // Fetch in parallel with rate limiting (DexScreener has rate limits)
        for chunk in token_addresses.chunks(5) {
            let futures: Vec<_> = chunk
                .iter()
                .map(|addr| async move {
                    let result = self.get_token_prices(*addr).await;
                    (*addr, result)
                })
                .collect();

            let chunk_results = futures::future::join_all(futures).await;

            for (addr, result) in chunk_results {
                if let Ok(price_info) = result {
                    results.insert(addr, price_info);
                } else if let Err(e) = result {
                    warn!("Failed to fetch DexScreener price for {:?}: {}", addr, e);
                }
            }

            // Rate limiting: wait 200ms between chunks
            if token_addresses.len() > 5 {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }

        Ok(results)
    }
}

/// Map DexScreener dexId to friendly DEX names
fn map_dex_id(dex_id: &str) -> String {
    match dex_id.to_lowercase().as_str() {
        "pancakeswap" | "pancakeswapv2" => "PancakeSwap".to_string(),
        "biswap" => "BiSwap".to_string(),
        "apeswap" => "ApeSwap".to_string(),
        "bakeryswap" => "BakerySwap".to_string(),
        "mdex" => "MDEX".to_string(),
        "babyswap" => "BabySwap".to_string(),
        "sushiswap" => "SushiSwap".to_string(),
        _ => dex_id.to_string(), // Return as-is if unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dex_id_mapping() {
        assert_eq!(map_dex_id("pancakeswap"), "PancakeSwap");
        assert_eq!(map_dex_id("biswap"), "BiSwap");
        assert_eq!(map_dex_id("unknown"), "unknown");
    }
}
