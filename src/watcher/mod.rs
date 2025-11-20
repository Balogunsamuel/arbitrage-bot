pub mod pool_stream;

use anyhow::Result;
use ethers::prelude::*;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use tracing::{error, info, warn};

use crate::config::Config;
use crate::utils::types::{PoolPair, PoolReserves};

pub use pool_stream::PoolWatcher;

/// Event emitted when pool reserves are updated
#[derive(Debug, Clone)]
pub struct PoolUpdateEvent {
    pub pool: PoolPair,
    pub reserves: PoolReserves,
}

/// Market watcher that monitors multiple pools across DEXes
pub struct MarketWatcher {
    config: Arc<Config>,
    provider: Arc<Provider<Ws>>,
    pool_watchers: Vec<PoolWatcher>,
    update_sender: broadcast::Sender<PoolUpdateEvent>,
}

impl MarketWatcher {
    /// Create a new market watcher with WebSocket reconnection logic
    pub async fn new(config: Arc<Config>) -> Result<Self> {
        if config.network.ws_urls.is_empty() {
            return Err(anyhow::anyhow!("No WebSocket URLs configured"));
        }

        let provider = Self::connect_with_fallback(&config.network.ws_urls).await?;
        let provider = Arc::new(provider);

        let (update_sender, _) = broadcast::channel(1000);

        Ok(Self {
            config,
            provider,
            pool_watchers: Vec::new(),
            update_sender,
        })
    }

    /// Connect to WebSocket with fallback to multiple URLs
    async fn connect_with_fallback(ws_urls: &[String]) -> Result<Provider<Ws>> {
        info!("Attempting to connect to WebSocket with {} fallback URLs", ws_urls.len());

        for (idx, ws_url) in ws_urls.iter().enumerate() {
            info!("Trying WebSocket URL {}/{}: {}", idx + 1, ws_urls.len(), ws_url);

            match Self::connect_with_retry(ws_url).await {
                Ok(provider) => {
                    info!("Successfully connected to WebSocket URL: {}", ws_url);
                    return Ok(provider);
                }
                Err(e) => {
                    warn!("Failed to connect to WebSocket URL {}: {}", ws_url, e);
                    if idx == ws_urls.len() - 1 {
                        error!("All WebSocket URLs failed. Last error: {}", e);
                        return Err(anyhow::anyhow!("All WebSocket URLs failed"));
                    }
                    info!("Trying next WebSocket URL...");
                }
            }
        }

        Err(anyhow::anyhow!("No WebSocket URLs available"))
    }

    /// Connect to WebSocket with exponential backoff retry
    async fn connect_with_retry(ws_url: &str) -> Result<Provider<Ws>> {
        let max_retries = 3;  // Reduced from 5 to fail faster and try next URL
        let mut retry_delay = Duration::from_secs(1);

        for attempt in 1..=max_retries {
            match Provider::<Ws>::connect(ws_url).await {
                Ok(provider) => {
                    info!("WebSocket connected successfully on attempt {}", attempt);
                    return Ok(provider);
                }
                Err(e) => {
                    if attempt == max_retries {
                        error!("Failed to connect to WebSocket after {} attempts: {}", max_retries, e);
                        return Err(e.into());
                    }
                    warn!(
                        "WebSocket connection attempt {} failed: {}. Retrying in {:?}...",
                        attempt, e, retry_delay
                    );
                    tokio::time::sleep(retry_delay).await;
                    retry_delay *= 2; // Exponential backoff
                }
            }
        }

        Err(anyhow::anyhow!("Failed to connect to WebSocket"))
    }

    /// Subscribe to pool updates
    pub fn subscribe(&self) -> broadcast::Receiver<PoolUpdateEvent> {
        self.update_sender.subscribe()
    }

    /// Start watching all configured pools
    pub async fn start(&mut self) -> Result<()> {
        info!("Starting market watcher...");

        // Initialize pool watchers for each token pair and DEX combination
        for pair_config in &self.config.trading.token_pairs {
            let token0: Address = pair_config.token0.address.parse()?;
            let token1: Address = pair_config.token1.address.parse()?;

            for dex_config in &self.config.trading.dexes {
                let factory: Address = dex_config.factory_address.parse()?;

                // Calculate pool address
                let pool_address = self.get_pair_address(factory, token0, token1).await?;

                if pool_address == Address::zero() {
                    warn!(
                        "Pool not found for {}/{} on {}",
                        pair_config.token0.symbol, pair_config.token1.symbol, dex_config.name
                    );
                    continue;
                }

                let pool_pair = PoolPair::new(
                    token0,
                    token1,
                    pool_address,
                    dex_config.name.clone(),
                );

                info!(
                    "Watching pool: {}/{} on {} at {:?}",
                    pair_config.token0.symbol, pair_config.token1.symbol, dex_config.name, pool_address
                );

                let watcher = PoolWatcher::new(
                    pool_pair,
                    self.provider.clone(),
                    self.update_sender.clone(),
                );

                self.pool_watchers.push(watcher);
            }
        }

        // Start all watchers
        for watcher in &mut self.pool_watchers {
            watcher.start().await?;
        }

        info!("Market watcher started, monitoring {} pools", self.pool_watchers.len());

        Ok(())
    }

    /// Get pair address from Uniswap V2 factory
    async fn get_pair_address(
        &self,
        factory: Address,
        token_a: Address,
        token_b: Address,
    ) -> Result<Address> {
        // Uniswap V2 Factory ABI (getPair function)
        abigen!(
            IUniswapV2Factory,
            r#"[
                function getPair(address tokenA, address tokenB) external view returns (address pair)
            ]"#
        );

        let factory_contract = IUniswapV2Factory::new(factory, self.provider.clone());
        let pair_address = factory_contract.get_pair(token_a, token_b).call().await?;

        Ok(pair_address)
    }
}
