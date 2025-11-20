use anyhow::{Context, Result};
use ethers::types::Address;
use serde::{Deserialize, Serialize};
use std::path::Path;

// Re-export commonly used types
// Note: TokenPair re-export available but currently unused
#[allow(unused_imports)]
pub use TokenPairConfig as TokenPair;

/// Main configuration structure for the arbitrage bot
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub network: NetworkConfig,
    pub wallet: WalletConfig,
    pub flashbots: FlashbotsConfig,
    pub trading: TradingConfig,
    pub monitoring: MonitoringConfig,
    pub database: DatabaseConfig,
    pub discovery: Option<DiscoveryConfig>,
    pub price_feed: Option<PriceFeedConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NetworkConfig {
    /// RPC endpoint for blockchain connection
    pub rpc_url: String,
    /// Multiple RPC endpoints for fallback (populated from env or config)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub rpc_urls: Vec<String>,
    /// WebSocket endpoint for real-time updates
    pub ws_url: Option<String>,
    /// Multiple WebSocket endpoints for fallback (populated from env or config)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub ws_urls: Vec<String>,
    /// Chain ID (56 for BSC, 97 for BSC testnet, 1 for Ethereum)
    pub chain_id: u64,
    /// Network name (for logging)
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WalletConfig {
    /// Private key for signing transactions (load from env)
    #[serde(skip_serializing)]
    pub private_key: String,
    /// Address derived from private key (optional, for validation)
    pub address: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FlashbotsConfig {
    /// Enable Flashbots bundle submission
    pub enabled: bool,
    /// Flashbots relay URL
    pub relay_url: String,
    /// Auth signing key for Flashbots
    #[serde(skip_serializing)]
    pub auth_key: String,
    /// Target block range for bundle inclusion
    pub max_block_range: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TradingConfig {
    /// Minimum profit threshold in USD to execute trade
    pub min_profit_usd: f64,
    /// Minimum profit percentage (e.g., 0.5 = 0.5%)
    pub min_profit_percent: f64,
    /// Maximum gas price in Gwei willing to pay
    pub max_gas_price_gwei: u64,
    /// Gas limit for arbitrage transactions
    pub gas_limit: u64,
    /// Slippage tolerance (e.g., 0.01 = 1%)
    pub slippage_tolerance: f64,
    /// DEX routers and factories to monitor
    pub dexes: Vec<DexConfig>,
    /// Token pairs to monitor for arbitrage
    pub token_pairs: Vec<TokenPairConfig>,
    /// Address of deployed atomic arbitrage contract
    pub arb_contract_address: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DexConfig {
    pub name: String,
    pub router_address: String,
    pub factory_address: String,
    /// Swap fee in basis points (e.g., 30 = 0.3%)
    pub fee_bps: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TokenPairConfig {
    pub token0: TokenConfig,
    pub token1: TokenConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TokenConfig {
    pub symbol: String,
    pub address: String,
    pub decimals: u8,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MonitoringConfig {
    /// Enable Prometheus metrics endpoint
    pub metrics_enabled: bool,
    /// Port for metrics server
    pub metrics_port: u16,
    /// Log level (trace, debug, info, warn, error)
    pub log_level: String,
    /// Log to file
    pub log_file: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DatabaseConfig {
    /// Redis connection URL
    pub redis_url: String,
    /// Enable state persistence
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DiscoveryConfig {
    /// Enable dynamic token pair discovery
    pub enabled: bool,
    /// Scan interval in seconds
    pub scan_interval_seconds: u64,
    /// Base token address (WBNB for BSC)
    pub base_token_address: String,
    /// Minimum liquidity in USD
    pub min_liquidity_usd: f64,
    /// Minimum 24h trading volume in USD
    pub min_volume_24h_usd: f64,
    /// Minimum token age in hours
    pub min_token_age_hours: u64,
    /// Maximum number of dynamic pairs to monitor
    pub max_dynamic_pairs: usize,
    /// Safety check configuration
    pub safety: SafetyConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SafetyConfig {
    /// Require verified contract on block explorer
    pub require_verified_contract: bool,
    /// Maximum buy tax percentage
    pub max_buy_tax_percent: f64,
    /// Maximum sell tax percentage
    pub max_sell_tax_percent: f64,
    /// Minimum holder count
    pub min_holder_count: u64,
    /// Enable honeypot detection
    pub enable_honeypot_check: bool,
    /// Blacklisted token addresses
    pub token_blacklist: Vec<String>,
    /// Whitelist mode
    pub whitelist_mode: bool,
    /// Whitelisted token addresses
    pub token_whitelist: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PriceFeedConfig {
    /// Enable API-based price fetching
    pub enabled: bool,
    /// 1inch API keys (loaded from env)
    #[serde(skip_serializing, skip_deserializing, default)]
    pub oneinch_api_keys: Vec<String>,
    /// OpenOcean API key (loaded from env)
    #[serde(skip_serializing, skip_deserializing, default)]
    pub openocean_api_key: String,
    /// OpenOcean API URL (loaded from env)
    pub openocean_api_url: String,
    /// Cache TTL in seconds (how long to cache prices)
    pub cache_ttl_seconds: u64,
    /// Fetch interval in seconds (how often to refresh prices)
    pub fetch_interval_seconds: u64,
}

impl Config {
    /// Load configuration from TOML file
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        // Load .env file if it exists
        dotenv::dotenv().ok();

        let contents = std::fs::read_to_string(path)
            .context("Failed to read config file")?;
        let mut config: Config = toml::from_str(&contents)
            .context("Failed to parse config file")?;

        // Load sensitive data from environment variables
        config.wallet.private_key = std::env::var("PRIVATE_KEY")
            .context("PRIVATE_KEY not set in environment")?;

        if config.flashbots.enabled {
            config.flashbots.auth_key = std::env::var("FLASHBOTS_AUTH_KEY")
                .context("FLASHBOTS_AUTH_KEY not set in environment")?;
        }

        // Load multiple RPC URLs from environment if available (comma-separated)
        if let Ok(rpc_urls_str) = std::env::var("BSC_RPC_URL") {
            config.network.rpc_urls = rpc_urls_str
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();

            // If we have multiple URLs, update the primary rpc_url to the first one
            if let Some(first_url) = config.network.rpc_urls.first() {
                config.network.rpc_url = first_url.clone();
            }
        }

        // Load multiple WebSocket URLs from environment if available (comma-separated)
        if let Ok(ws_urls_str) = std::env::var("BSC_WS_URL") {
            config.network.ws_urls = ws_urls_str
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();

            // If we have multiple WS URLs, update the primary ws_url to the first one
            if let Some(first_url) = config.network.ws_urls.first() {
                config.network.ws_url = Some(first_url.clone());
            }
        }

        // If no URLs from env, fallback to using the single URL from config as the list
        if config.network.rpc_urls.is_empty() {
            config.network.rpc_urls.push(config.network.rpc_url.clone());
        }

        if config.network.ws_urls.is_empty() {
            if let Some(ref ws_url) = config.network.ws_url {
                config.network.ws_urls.push(ws_url.clone());
            }
        }

        // Load API keys for price feeds if enabled
        if let Some(ref mut price_feed) = config.price_feed {
            if price_feed.enabled {
                // Load 1inch API keys
                let mut oneinch_keys = Vec::new();
                if let Ok(key1) = std::env::var("ONEINCH_API_KEY_1") {
                    oneinch_keys.push(key1);
                }
                if let Ok(key2) = std::env::var("ONEINCH_API_KEY_2") {
                    oneinch_keys.push(key2);
                }
                if let Ok(key3) = std::env::var("ONEINCH_API_KEY_3") {
                    oneinch_keys.push(key3);
                }

                if oneinch_keys.is_empty() {
                    anyhow::bail!("Price feed enabled but no ONEINCH_API_KEY_* found in environment");
                }
                price_feed.oneinch_api_keys = oneinch_keys;

                // Load OpenOcean API key and URL
                price_feed.openocean_api_key = std::env::var("OPENOCEAN_API_KEY")
                    .context("OPENOCEAN_API_KEY not set in environment")?;

                if let Ok(url) = std::env::var("OPENOCEAN_API_URL") {
                    price_feed.openocean_api_url = url;
                }
            }
        }

        Ok(config)
    }

    /// Validate configuration
    pub fn validate(&self) -> Result<()> {
        // Validate private key format
        if !self.wallet.private_key.starts_with("0x") && self.wallet.private_key.len() != 64 {
            anyhow::bail!("Invalid private key format");
        }

        // Validate profit thresholds
        if self.trading.min_profit_usd < 0.0 {
            anyhow::bail!("min_profit_usd must be positive");
        }

        if self.trading.min_profit_percent < 0.0 || self.trading.min_profit_percent > 100.0 {
            anyhow::bail!("min_profit_percent must be between 0 and 100");
        }

        // Validate slippage
        if self.trading.slippage_tolerance < 0.0 || self.trading.slippage_tolerance > 1.0 {
            anyhow::bail!("slippage_tolerance must be between 0 and 1");
        }

        // Validate DEX configs
        if self.trading.dexes.is_empty() {
            anyhow::bail!("At least one DEX must be configured");
        }

        // Validate token pairs
        if self.trading.token_pairs.is_empty() {
            anyhow::bail!("At least one token pair must be configured");
        }

        Ok(())
    }

    /// Get parsed arbitrage contract address
    pub fn get_arb_contract_address(&self) -> Result<Address> {
        self.trading.arb_contract_address.parse()
            .context("Invalid arbitrage contract address")
    }

    /// Parse token address from hex string
    #[allow(dead_code)]
    pub fn parse_address(addr: &str) -> Result<Address> {
        addr.parse().context("Invalid address format")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_validation() {
        // Test will be implemented with actual config file
    }
}
