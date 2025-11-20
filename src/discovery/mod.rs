/// Dynamic Token Pair Discovery Module
///
/// This module implements a proactive token discovery system that:
/// - Scans DEX factories for new WBNB pairs
/// - Validates token safety (honeypot, taxes, liquidity)
/// - Manages dynamic token pair lifecycle
/// - Integrates with the existing arbitrage detection system

pub mod scanner;
pub mod validator;
pub mod manager;

use anyhow::Result;
use ethers::providers::{Http, Provider};
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio::time::{interval, Duration};
use tracing::{info, warn, error, debug};

use crate::config::{Config, DiscoveryConfig, DexConfig, TokenPairConfig};

pub use scanner::DexScanner;
pub use validator::TokenValidator;
pub use manager::DynamicPairManager;

/// Discovery service that coordinates token scanning and validation
#[allow(dead_code)]
pub struct DiscoveryService {
    config: DiscoveryConfig,
    dex_configs: Vec<DexConfig>,
    scanner: DexScanner,
    validator: TokenValidator,
    manager: DynamicPairManager,
    provider: Arc<Provider<Http>>,
}

impl DiscoveryService {
    /// Create a new discovery service
    pub fn new(
        config: &Config,
        provider: Arc<Provider<Http>>,
        pair_update_tx: broadcast::Sender<TokenPairConfig>,
    ) -> Result<Self> {
        let discovery_config = config.discovery.clone().ok_or_else(|| {
            anyhow::anyhow!("Discovery configuration not found")
        })?;

        if !discovery_config.enabled {
            return Err(anyhow::anyhow!("Discovery is not enabled in config"));
        }

        let scanner = DexScanner::new(
            config.trading.dexes.clone(),
            discovery_config.base_token_address.clone(),
            provider.clone(),
        );

        let validator = TokenValidator::new(
            discovery_config.safety.clone(),
            provider.clone(),
        );

        let manager = DynamicPairManager::new(
            discovery_config.max_dynamic_pairs,
            pair_update_tx,
        );

        info!(
            "Discovery service initialized - scanning every {}s for WBNB pairs",
            discovery_config.scan_interval_seconds
        );
        info!(
            "Filters: min_liquidity=${:.0}, min_volume_24h=${:.0}, min_age={}h",
            discovery_config.min_liquidity_usd,
            discovery_config.min_volume_24h_usd,
            discovery_config.min_token_age_hours
        );

        Ok(Self {
            config: discovery_config,
            dex_configs: config.trading.dexes.clone(),
            scanner,
            validator,
            manager,
            provider,
        })
    }

    /// Start the discovery service (runs in background)
    pub async fn start(self: Arc<Self>) {
        let scan_interval = Duration::from_secs(self.config.scan_interval_seconds);
        let mut ticker = interval(scan_interval);

        info!("Starting dynamic token discovery service...");

        loop {
            ticker.tick().await;

            if let Err(e) = self.scan_and_update().await {
                error!("Discovery scan failed: {}", e);
            }
        }
    }

    /// Perform a single scan and update cycle
    async fn scan_and_update(&self) -> Result<()> {
        info!("Starting discovery scan across {} DEXs", self.dex_configs.len());

        // Step 1: Scan all DEX factories for new WBNB pairs
        let discovered_pairs = self.scanner.scan_all_dexes().await?;
        debug!("Discovered {} potential pairs", discovered_pairs.len());

        if discovered_pairs.is_empty() {
            info!("No new pairs discovered this cycle");
            return Ok(());
        }

        // Step 2: Filter by liquidity and volume
        let mut filtered_pairs = Vec::new();
        for pair_info in discovered_pairs {
            // Check liquidity threshold
            if pair_info.liquidity_usd < self.config.min_liquidity_usd {
                debug!(
                    "Pair {} rejected: liquidity ${:.2} < ${:.2}",
                    pair_info.token_address,
                    pair_info.liquidity_usd,
                    self.config.min_liquidity_usd
                );
                continue;
            }

            // Check volume threshold (if available)
            if let Some(volume) = pair_info.volume_24h_usd {
                if volume < self.config.min_volume_24h_usd {
                    debug!(
                        "Pair {} rejected: volume ${:.2} < ${:.2}",
                        pair_info.token_address,
                        volume,
                        self.config.min_volume_24h_usd
                    );
                    continue;
                }
            }

            filtered_pairs.push(pair_info);
        }

        info!("After liquidity/volume filter: {} pairs", filtered_pairs.len());

        if filtered_pairs.is_empty() {
            return Ok(());
        }

        // Step 3: Validate tokens for safety
        let mut validated_pairs = Vec::new();
        for pair_info in filtered_pairs {
            match self.validator.validate_token(&pair_info.token_address).await {
                Ok(true) => {
                    info!(
                        "Token {} passed safety validation (liquidity: ${:.2})",
                        pair_info.token_symbol,
                        pair_info.liquidity_usd
                    );
                    validated_pairs.push(pair_info);
                }
                Ok(false) => {
                    warn!(
                        "Token {} failed safety validation",
                        pair_info.token_symbol
                    );
                }
                Err(e) => {
                    error!(
                        "Error validating token {}: {}",
                        pair_info.token_symbol, e
                    );
                }
            }
        }

        info!("After safety validation: {} pairs", validated_pairs.len());

        // Step 4: Add to dynamic pair manager
        for pair_info in validated_pairs {
            let token_pair = TokenPairConfig {
                token0: crate::config::TokenConfig {
                    symbol: "WBNB".to_string(),
                    address: self.config.base_token_address.clone(),
                    decimals: 18,
                },
                token1: crate::config::TokenConfig {
                    symbol: pair_info.token_symbol.clone(),
                    address: pair_info.token_address.clone(),
                    decimals: pair_info.decimals,
                },
            };

            if let Err(e) = self.manager.add_pair(token_pair, pair_info.liquidity_usd).await {
                warn!("Failed to add pair {}: {}", pair_info.token_symbol, e);
            }
        }

        // Step 5: Remove pairs that no longer meet criteria
        self.manager.cleanup_stale_pairs().await?;

        info!("Discovery scan complete. Active dynamic pairs: {}",
              self.manager.active_pair_count().await);

        Ok(())
    }
}

/// Information about a discovered token pair
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct DiscoveredPairInfo {
    pub token_address: String,
    pub token_symbol: String,
    pub decimals: u8,
    pub liquidity_usd: f64,
    pub volume_24h_usd: Option<f64>,
    pub dex_name: String,
}
