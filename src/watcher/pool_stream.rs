use anyhow::Result;
use ethers::prelude::*;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use tracing::{debug, error, warn};

use crate::utils::types::{PoolPair, PoolReserves};
use crate::watcher::PoolUpdateEvent;

/// Watches a single liquidity pool for reserve changes
pub struct PoolWatcher {
    pool: PoolPair,
    provider: Arc<Provider<Ws>>,
    update_sender: broadcast::Sender<PoolUpdateEvent>,
}

impl PoolWatcher {
    pub fn new(
        pool: PoolPair,
        provider: Arc<Provider<Ws>>,
        update_sender: broadcast::Sender<PoolUpdateEvent>,
    ) -> Self {
        Self {
            pool,
            provider,
            update_sender,
        }
    }

    /// Start watching the pool for Sync events
    pub async fn start(&mut self) -> Result<()> {
        // Uniswap V2 Pair ABI
        abigen!(
            IUniswapV2Pair,
            r#"[
                event Sync(uint112 reserve0, uint112 reserve1)
                function getReserves() external view returns (uint112 reserve0, uint112 reserve1, uint32 blockTimestampLast)
            ]"#
        );

        let contract = IUniswapV2Pair::new(self.pool.pool_address, self.provider.clone());

        // Get initial reserves
        let initial_reserves = self.fetch_reserves().await?;
        debug!(
            "Initial reserves for pool {:?}: {} / {}",
            self.pool.pool_address, initial_reserves.reserve0, initial_reserves.reserve1
        );

        // Emit initial state
        let _ = self.update_sender.send(PoolUpdateEvent {
            pool: self.pool.clone(),
            reserves: initial_reserves,
        });

        // Subscribe to Sync events
        let pool = self.pool.clone();
        let sender = self.update_sender.clone();
        let provider = self.provider.clone();

        tokio::spawn(async move {
            // Infinite loop to reconnect when stream fails
            let mut reconnect_delay = Duration::from_secs(1);
            let max_reconnect_delay = Duration::from_secs(60);

            loop {
                debug!("Starting event stream for pool {:?}", pool.pool_address);

                let events = contract.event::<SyncFilter>();
                let mut stream = match events.stream().await {
                    Ok(s) => {
                        debug!("Event stream connected for pool {:?}", pool.pool_address);
                        reconnect_delay = Duration::from_secs(1); // Reset delay on success
                        s
                    }
                    Err(e) => {
                        error!("Failed to create event stream for pool {:?}: {}", pool.pool_address, e);
                        warn!("Retrying in {:?}...", reconnect_delay);
                        tokio::time::sleep(reconnect_delay).await;
                        reconnect_delay = std::cmp::min(reconnect_delay * 2, max_reconnect_delay);
                        continue;
                    }
                };

                // Cache block number and update it every 10 events to reduce RPC calls
                let mut cached_block_number = 0u64;
                let mut event_count = 0u64;

                // Process events until stream fails
                while let Some(event_result) = stream.next().await {
                    match event_result {
                        Ok(event) => {
                            // Update block number only every 10 events instead of every event
                            // This dramatically reduces RPC calls while keeping reasonably accurate block info
                            if event_count % 10 == 0 {
                                if let Ok(bn) = provider.get_block_number().await {
                                    cached_block_number = bn.as_u64();
                                }
                            }
                            event_count += 1;

                            let timestamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap()
                                .as_secs();

                            let reserves = PoolReserves {
                                reserve0: U256::from(event.reserve_0),
                                reserve1: U256::from(event.reserve_1),
                                block_number: cached_block_number,
                                timestamp,
                            };

                            // Removed noisy pool update logs - prices are shown by detector instead

                            let _ = sender.send(PoolUpdateEvent {
                                pool: pool.clone(),
                                reserves,
                            });
                        }
                        Err(e) => {
                            error!("Error receiving Sync event for pool {:?}: {}", pool.pool_address, e);
                            // Stream failed, break inner loop to reconnect
                            break;
                        }
                    }
                }

                // Stream ended, will reconnect after delay
                warn!("Event stream ended for pool {:?}, reconnecting in {:?}...", pool.pool_address, reconnect_delay);
                tokio::time::sleep(reconnect_delay).await;
                reconnect_delay = std::cmp::min(reconnect_delay * 2, max_reconnect_delay);
            }
        });

        Ok(())
    }

    /// Fetch current reserves from the pool
    async fn fetch_reserves(&self) -> Result<PoolReserves> {
        abigen!(
            IUniswapV2Pair,
            r#"[
                function getReserves() external view returns (uint112 reserve0, uint112 reserve1, uint32 blockTimestampLast)
            ]"#
        );

        let contract = IUniswapV2Pair::new(self.pool.pool_address, self.provider.clone());
        let (reserve0, reserve1, _) = contract.get_reserves().call().await?;

        let block_number = self.provider.get_block_number().await?.as_u64();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        Ok(PoolReserves {
            reserve0: U256::from(reserve0),
            reserve1: U256::from(reserve1),
            block_number,
            timestamp,
        })
    }
}

impl Clone for PoolWatcher {
    fn clone(&self) -> Self {
        Self {
            pool: self.pool.clone(),
            provider: self.provider.clone(),
            update_sender: self.update_sender.clone(),
        }
    }
}
