use anyhow::Result;
use ethers::types::Address;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, error, info};

use super::types::{DexPrice, PriceFeedError, TokenPriceInfo};

const BSC_CHAIN_ID: &str = "bsc";

/// OpenOcean API client for fetching prices across multiple DEXes
pub struct OpenOceanClient {
    client: Client,
    api_key: String,
    api_url: String,
}

#[derive(Debug, Deserialize)]
struct OpenOceanQuoteResponse {
    code: i32,
    data: Option<QuoteData>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QuoteData {
    #[serde(rename = "inToken")]
    in_token: OOTokenInfo,

    #[serde(rename = "outToken")]
    out_token: OOTokenInfo,

    #[serde(rename = "inAmount")]
    in_amount: String,

    #[serde(rename = "outAmount")]
    out_amount: String,

    #[serde(rename = "estimatedGas")]
    estimated_gas: Option<String>,

    // Route information
    #[serde(rename = "path")]
    path: Option<RoutePath>,

    // Price impact
    #[serde(rename = "priceImpact")]
    price_impact: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct RoutePath {
    routes: Vec<Route>,
}

#[derive(Debug, Deserialize)]
struct Route {
    dex: String,
    percentage: f64,
    #[serde(rename = "subRoutes")]
    sub_routes: Option<Vec<SubRoute>>,
}

#[derive(Debug, Deserialize)]
struct SubRoute {
    dex: String,
    #[serde(rename = "fromToken")]
    from_token: String,
    #[serde(rename = "toToken")]
    to_token: String,
}

#[derive(Debug, Deserialize)]
struct OOTokenInfo {
    address: String,
    symbol: String,
    decimals: u8,
}

#[derive(Debug, Deserialize)]
struct OpenOceanTokenPriceResponse {
    code: i32,
    data: Option<HashMap<String, TokenPriceData>>,
}

#[derive(Debug, Deserialize)]
struct TokenPriceData {
    price: f64,
    symbol: String,
    decimals: u8,
}

impl OpenOceanClient {
    pub fn new(api_key: String, api_url: String) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("Failed to build HTTP client");

        Self {
            client,
            api_key,
            api_url,
        }
    }

    /// Get quote for a token pair
    pub async fn get_quote(
        &self,
        from_token: Address,
        to_token: Address,
        amount: &str,
        slippage: f64,
    ) -> Result<OpenOceanQuoteResponse, PriceFeedError> {
        let url = format!("{}/v3/{}/quote", self.api_url, BSC_CHAIN_ID);

        let params = [
            ("inTokenAddress", format!("{:?}", from_token)),
            ("outTokenAddress", format!("{:?}", to_token)),
            ("amount", amount.to_string()),
            ("slippage", slippage.to_string()),
            ("gasPrice", "5".to_string()), // 5 Gwei default
            ("apikey", self.api_key.clone()), // OpenOcean uses query param for API key
        ];

        debug!(
            "Fetching OpenOcean quote: {} -> {}",
            format!("{:?}", from_token),
            format!("{:?}", to_token)
        );

        let response = self
            .client
            .get(&url)
            .query(&params)
            .send()
            .await?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();

            if status.as_u16() == 429 {
                return Err(PriceFeedError::RateLimitExceeded);
            }

            error!("OpenOcean API error ({}): {}", status, error_text);
            return Err(PriceFeedError::ApiError(format!(
                "Status {}: {}",
                status, error_text
            )));
        }

        let quote: OpenOceanQuoteResponse = response.json().await?;

        if quote.code != 200 {
            return Err(PriceFeedError::ApiError(
                quote.error.unwrap_or_else(|| "Unknown error".to_string()),
            ));
        }

        Ok(quote)
    }

    /// Get token prices across DEXes
    pub async fn get_token_prices(
        &self,
        token_address: Address,
        quote_token: Address,
        amount_in: &str,
    ) -> Result<TokenPriceInfo, PriceFeedError> {
        let quote_response = self
            .get_quote(token_address, quote_token, amount_in, 1.0)
            .await?;

        let data = quote_response
            .data
            .ok_or_else(|| PriceFeedError::NoPriceData(format!("{:?}", token_address)))?;

        let mut dex_prices = Vec::new();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        // Calculate price from quote
        let amount_in_f64: f64 = amount_in.parse().unwrap_or(1.0);
        let amount_out_f64: f64 = data.out_amount.parse().unwrap_or(0.0);

        // Adjust for decimals
        let from_decimals = data.in_token.decimals;
        let to_decimals = data.out_token.decimals;

        let price = if amount_in_f64 > 0.0 {
            (amount_out_f64 / 10f64.powi(to_decimals as i32))
                / (amount_in_f64 / 10f64.powi(from_decimals as i32))
        } else {
            0.0
        };

        // Extract DEX-specific prices from routing if available
        if let Some(path) = data.path {
            let mut dex_map: HashMap<String, f64> = HashMap::new();

            for route in path.routes {
                *dex_map.entry(route.dex.clone()).or_insert(0.0) += route.percentage;
            }

            // For now, we just store the aggregated price with DEX breakdown
            for (dex_name, percentage) in dex_map {
                dex_prices.push(DexPrice {
                    dex_name: dex_name.clone(),
                    price: price * (percentage / 100.0), // Weighted by routing percentage
                    liquidity_usd: None,
                    volume_24h_usd: None,
                    timestamp,
                });
            }
        }

        // Add aggregated price
        if dex_prices.is_empty() {
            dex_prices.push(DexPrice {
                dex_name: "openocean_aggregated".to_string(),
                price,
                liquidity_usd: None,
                volume_24h_usd: None,
                timestamp,
            });
        }

        let average_price = dex_prices.iter().map(|d| d.price).sum::<f64>() / dex_prices.len() as f64;
        let max_price = dex_prices
            .iter()
            .map(|d| d.price)
            .max_by(|a, b| a.partial_cmp(b).unwrap())
            .unwrap_or(0.0);
        let min_price = dex_prices
            .iter()
            .map(|d| d.price)
            .min_by(|a, b| a.partial_cmp(b).unwrap())
            .unwrap_or(0.0);

        let price_spread_percent = if min_price > 0.0 {
            ((max_price - min_price) / min_price) * 100.0
        } else {
            0.0
        };

        Ok(TokenPriceInfo {
            token_address,
            symbol: data.in_token.symbol,
            dex_prices,
            average_price,
            max_price,
            min_price,
            price_spread_percent,
            fetched_at: timestamp,
        })
    }

    /// Get direct token prices (USD values)
    pub async fn get_token_usd_prices(
        &self,
        token_addresses: Vec<Address>,
    ) -> Result<HashMap<Address, f64>, PriceFeedError> {
        let url = format!("{}/v3/{}/token-price", self.api_url, BSC_CHAIN_ID);

        let addresses_str = token_addresses
            .iter()
            .map(|a| format!("{:?}", a))
            .collect::<Vec<_>>()
            .join(",");

        let params = [
            ("addresses", addresses_str),
            ("apikey", self.api_key.clone()),
        ];

        let response = self
            .client
            .get(&url)
            .query(&params)
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(PriceFeedError::ApiError(error_text));
        }

        let price_response: OpenOceanTokenPriceResponse = response.json().await?;

        if price_response.code != 200 {
            return Err(PriceFeedError::ApiError("Failed to get prices".to_string()));
        }

        let data = price_response
            .data
            .ok_or_else(|| PriceFeedError::NoPriceData("No data".to_string()))?;

        let mut result = HashMap::new();
        for (address_str, price_data) in data {
            if let Ok(address) = address_str.parse() {
                result.insert(address, price_data.price);
            }
        }

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_openocean_client() {
        // Test structure (needs real API key to run)
    }
}
