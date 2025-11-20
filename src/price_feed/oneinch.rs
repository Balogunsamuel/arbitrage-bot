use anyhow::{Context, Result};
use ethers::types::Address;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, error, info, warn};

use super::types::{DexPrice, PriceFeedError, TokenPriceInfo};

const ONEINCH_API_BASE_URL: &str = "https://api.1inch.dev";
const BSC_CHAIN_ID: u32 = 56;

/// 1inch API client for fetching prices across multiple DEXes
pub struct OneInchClient {
    client: Client,
    api_keys: Vec<String>,
    current_key_index: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    chain_id: u32,
}

#[derive(Debug, Deserialize)]
struct OneInchQuoteResponse {
    #[serde(rename = "dstAmount")]
    dst_amount: String,

    #[serde(rename = "srcToken", default)]
    src_token: Option<TokenInfo>,

    #[serde(rename = "dstToken", default)]
    dst_token: Option<TokenInfo>,

    #[serde(default)]
    protocols: Option<Vec<Vec<Vec<ProtocolRoute>>>>,
}

#[derive(Debug, Deserialize)]
struct TokenInfo {
    address: String,
    symbol: String,
    decimals: u8,
}

#[derive(Debug, Deserialize)]
struct ProtocolRoute {
    name: String,
    part: f64,
    #[serde(rename = "fromTokenAddress")]
    from_token_address: String,
    #[serde(rename = "toTokenAddress")]
    to_token_address: String,
}

#[derive(Debug, Deserialize)]
struct OneInchLiquiditySourcesResponse {
    protocols: Vec<LiquiditySource>,
}

#[derive(Debug, Deserialize)]
struct LiquiditySource {
    id: String,
    title: String,
    img: Option<String>,
}

impl OneInchClient {
    pub fn new(api_keys: Vec<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("Failed to build HTTP client");

        Self {
            client,
            api_keys,
            current_key_index: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            chain_id: BSC_CHAIN_ID,
        }
    }

    /// Get the next API key (round-robin for rate limit distribution)
    fn get_api_key(&self) -> String {
        let index = self
            .current_key_index
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            % self.api_keys.len();
        self.api_keys[index].clone()
    }

    /// Get quote for a token pair (returns amount out for 1 token in)
    pub async fn get_quote(
        &self,
        from_token: Address,
        to_token: Address,
        amount: &str,
    ) -> Result<OneInchQuoteResponse, PriceFeedError> {
        let url = format!(
            "{}/swap/v6.0/{}/quote",
            ONEINCH_API_BASE_URL, self.chain_id
        );

        let api_key = self.get_api_key();

        let params = [
            ("src", format!("{:?}", from_token)),
            ("dst", format!("{:?}", to_token)),
            ("amount", amount.to_string()),
        ];

        debug!("Fetching 1inch quote: {} -> {}", format!("{:?}", from_token), format!("{:?}", to_token));

        let response = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .query(&params)
            .send()
            .await?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();

            if status.as_u16() == 429 {
                return Err(PriceFeedError::RateLimitExceeded);
            }

            error!("1inch API error ({}): {}", status, error_text);
            return Err(PriceFeedError::ApiError(format!(
                "Status {}: {}",
                status, error_text
            )));
        }

        // First get the response text for debugging
        let response_text = response.text().await?;
        debug!("1inch API response: {}", response_text);

        // Try to parse it
        let quote: OneInchQuoteResponse = serde_json::from_str(&response_text)
            .map_err(|e| PriceFeedError::ParseError(format!("Failed to parse 1inch response: {}. Response was: {}", e, response_text)))?;

        Ok(quote)
    }

    /// Get prices for a token across multiple DEXes
    pub async fn get_token_prices(
        &self,
        token_address: Address,
        quote_token: Address, // Usually USDT or BUSD for BSC
        amount_in: &str,
    ) -> Result<TokenPriceInfo, PriceFeedError> {
        let quote_response = self.get_quote(token_address, quote_token, amount_in).await?;

        // Parse the protocols used and extract DEX-specific prices
        let mut dex_prices = Vec::new();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        if let Some(protocols) = quote_response.protocols {
            // Extract unique DEX names from routing
            let mut dex_map: HashMap<String, f64> = HashMap::new();

            for route_group in protocols {
                for route in route_group {
                    for protocol in route {
                        let dex_name = protocol.name.clone();
                        *dex_map.entry(dex_name).or_insert(0.0) += protocol.part;
                    }
                }
            }

        }

        // Calculate price from the quote response
        let amount_in_f64: f64 = amount_in.parse().unwrap_or(1.0);
        let amount_out_f64: f64 = quote_response.dst_amount.parse().unwrap_or(0.0);

        // Since v6 API might not return token info, assume 18 decimals for BSC tokens
        let from_decimals = quote_response.src_token.as_ref().map(|t| t.decimals).unwrap_or(18);
        let to_decimals = quote_response.dst_token.as_ref().map(|t| t.decimals).unwrap_or(18);

        let price = if amount_in_f64 > 0.0 {
            (amount_out_f64 / 10f64.powi(to_decimals as i32)) /
            (amount_in_f64 / 10f64.powi(from_decimals as i32))
        } else {
            0.0
        };

        // Add aggregated price as a single entry
        // Note: 1inch aggregates across DEXes, so we get one optimal price
        if dex_prices.is_empty() {
            dex_prices.push(DexPrice {
                dex_name: "1inch_aggregated".to_string(),
                price,
                liquidity_usd: None,
                volume_24h_usd: None,
                timestamp,
            });
        }

        let average_price = dex_prices.first().map(|d| d.price).unwrap_or(0.0);
        let max_price = average_price;
        let min_price = average_price;

        // Get symbol from token info if available, otherwise use "UNKNOWN"
        let symbol = quote_response.src_token
            .as_ref()
            .map(|t| t.symbol.clone())
            .unwrap_or_else(|| "UNKNOWN".to_string());

        Ok(TokenPriceInfo {
            token_address,
            symbol,
            dex_prices,
            average_price,
            max_price,
            min_price,
            price_spread_percent: 0.0, // No spread since 1inch aggregates
            fetched_at: timestamp,
        })
    }

    /// Get available liquidity sources (DEXes) supported by 1inch
    pub async fn get_liquidity_sources(&self) -> Result<Vec<String>, PriceFeedError> {
        let url = format!(
            "{}/swap/v6.0/{}/liquidity-sources",
            ONEINCH_API_BASE_URL, self.chain_id
        );

        let api_key = self.get_api_key();

        let response = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(PriceFeedError::ApiError(error_text));
        }

        let sources: OneInchLiquiditySourcesResponse = response.json().await?;
        Ok(sources.protocols.into_iter().map(|s| s.title).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_liquidity_sources() {
        let client = OneInchClient::new(vec!["test_key".to_string()]);
        // This will fail without a real API key, but shows the structure
        // let sources = client.get_liquidity_sources().await;
    }
}
