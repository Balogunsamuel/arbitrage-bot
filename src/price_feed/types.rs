use ethers::types::Address;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DexPrice {
    /// DEX name (e.g., "PancakeSwap", "BiSwap")
    pub dex_name: String,

    /// Price of token in quote currency (e.g., how much USDT per 1 token)
    pub price: f64,

    /// Liquidity available in the pool (in USD)
    pub liquidity_usd: Option<f64>,

    /// Trading volume in last 24h (in USD)
    pub volume_24h_usd: Option<f64>,

    /// Timestamp when price was fetched
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPriceInfo {
    /// Token address
    pub token_address: Address,

    /// Token symbol (e.g., "WBNB", "USDT")
    pub symbol: String,

    /// Prices across different DEXes
    pub dex_prices: Vec<DexPrice>,

    /// Average price across all DEXes
    pub average_price: f64,

    /// Highest price found
    pub max_price: f64,

    /// Lowest price found
    pub min_price: f64,

    /// Price spread percentage (max - min) / min * 100
    pub price_spread_percent: f64,

    /// When this data was fetched
    pub fetched_at: u64,
}

impl TokenPriceInfo {
    /// Calculate arbitrage opportunity if spread is significant
    pub fn has_arbitrage_opportunity(&self, min_spread_percent: f64) -> bool {
        self.price_spread_percent >= min_spread_percent
    }

    /// Get the DEX with lowest price (buy here)
    pub fn get_buy_dex(&self) -> Option<&DexPrice> {
        self.dex_prices.iter().min_by(|a, b| {
            a.price.partial_cmp(&b.price).unwrap_or(std::cmp::Ordering::Equal)
        })
    }

    /// Get the DEX with highest price (sell here)
    pub fn get_sell_dex(&self) -> Option<&DexPrice> {
        self.dex_prices.iter().max_by(|a, b| {
            a.price.partial_cmp(&b.price).unwrap_or(std::cmp::Ordering::Equal)
        })
    }
}

/// Response format for multi-token price queries
pub type TokenPricesMap = HashMap<Address, TokenPriceInfo>;

#[derive(Error, Debug)]
pub enum PriceFeedError {
    #[error("HTTP request failed: {0}")]
    RequestError(#[from] reqwest::Error),

    #[error("API error: {0}")]
    ApiError(String),

    #[error("Parse error: {0}")]
    ParseError(String),

    #[error("No price data available for token {0}")]
    NoPriceData(String),

    #[error("Rate limit exceeded")]
    RateLimitExceeded,

    #[error("Invalid response from API")]
    InvalidResponse,
}
