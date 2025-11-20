pub mod signer;
pub mod trade_executor;

use anyhow::Result;
use ethers::prelude::*;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn, error, debug};

use crate::builder::BundleBuilder;
use crate::config::Config;
use crate::flashbots::FlashbotsRelayClient;
use crate::simulator::Simulator;
use crate::utils::types::{ArbitrageOpportunity, ExecutionResult};
use crate::utils::rate_limiter::GlobalRateLimiter;
use crate::utils::dedup::OpportunityDeduplicator;

pub use signer::WalletManager;
pub use trade_executor::TradeExecutor;

/// Executes arbitrage opportunities via Flashbots or direct submission
pub struct Executor {
    config: Arc<Config>,
    wallet_manager: Arc<WalletManager>,
    simulator: Arc<Simulator>,
    bundle_builder: Arc<BundleBuilder>,
    flashbots_client: Option<Arc<FlashbotsRelayClient>>,
    provider: Arc<Provider<Http>>,
    execution_history: Arc<RwLock<Vec<ExecutionResult>>>,
    rate_limiter: Arc<GlobalRateLimiter>,
    deduplicator: Arc<OpportunityDeduplicator>,
}

impl Executor {
    pub async fn new(config: Arc<Config>) -> Result<Self> {
        let provider = Self::connect_http_with_fallback(&config.network.rpc_urls)?;
        let provider = Arc::new(provider);

        let wallet_manager = Arc::new(WalletManager::new(config.clone())?);
        let signer = wallet_manager.get_signer(provider.clone());

        let simulator = Arc::new(Simulator::new(config.clone(), provider.clone()));
        let bundle_builder = Arc::new(BundleBuilder::new(config.clone(), signer));

        let flashbots_client = if config.flashbots.enabled {
            Some(Arc::new(FlashbotsRelayClient::new(&config)?))
        } else {
            None
        };

        // Create rate limiters with conservative settings for public RPC nodes
        let rate_limiter = Arc::new(GlobalRateLimiter::with_limits(
            10,  // 10 RPC calls per second
            2,   // 2 executions per second
            5,   // 5 simulations per second
        ));

        // Create deduplicator with 30 second TTL
        let deduplicator = Arc::new(OpportunityDeduplicator::new(30));

        Ok(Self {
            config,
            wallet_manager,
            simulator,
            bundle_builder,
            flashbots_client,
            provider,
            execution_history: Arc::new(RwLock::new(Vec::new())),
            rate_limiter,
            deduplicator,
        })
    }

    /// Connect to HTTP RPC with fallback to multiple URLs
    fn connect_http_with_fallback(rpc_urls: &[String]) -> Result<Provider<Http>> {
        if rpc_urls.is_empty() {
            return Err(anyhow::anyhow!("No RPC URLs configured"));
        }

        info!("Attempting to connect to HTTP RPC with {} fallback URLs", rpc_urls.len());

        for (idx, rpc_url) in rpc_urls.iter().enumerate() {
            info!("Trying RPC URL {}/{}: {}", idx + 1, rpc_urls.len(), rpc_url);

            match Provider::<Http>::try_from(rpc_url.as_str()) {
                Ok(provider) => {
                    info!("Successfully connected to RPC URL: {}", rpc_url);
                    return Ok(provider);
                }
                Err(e) => {
                    warn!("Failed to connect to RPC URL {}: {}", rpc_url, e);
                    if idx == rpc_urls.len() - 1 {
                        error!("All RPC URLs failed. Last error: {}", e);
                        return Err(anyhow::anyhow!("All RPC URLs failed"));
                    }
                    info!("Trying next RPC URL...");
                }
            }
        }

        Err(anyhow::anyhow!("No RPC URLs available"))
    }

    /// Execute an arbitrage opportunity
    pub async fn execute(&self, opportunity: ArbitrageOpportunity) -> Result<ExecutionResult> {
        // Check if this is a duplicate opportunity
        if !self.deduplicator.should_execute(&opportunity).await {
            debug!("Skipping duplicate opportunity: {}", opportunity.id);
            return Err(anyhow::anyhow!("Duplicate opportunity"));
        }

        // Apply execution rate limiting
        self.rate_limiter.execution_limiter.acquire().await;

        info!("Executing arbitrage opportunity: {}", opportunity.id);

        // Build transaction with RPC rate limiting
        self.rate_limiter.rpc_limiter.acquire().await;
        let tx_data = self
            .bundle_builder
            .tx_builder
            .build_unsigned_tx(&opportunity)
            .await?;

        // Simulate transaction with simulation rate limiting
        self.rate_limiter.simulation_limiter.acquire().await;
        let sim_result = self
            .simulator
            .simulate(&opportunity, tx_data.data().cloned().unwrap_or_default(), self.wallet_manager.address())
            .await?;

        if !sim_result.success {
            warn!(
                "Simulation failed for opportunity {}: {:?}",
                opportunity.id, sim_result.error_message
            );
            // Remove from dedup cache so we can retry if it appears again
            self.deduplicator.remove(&opportunity.id).await;
            return Err(anyhow::anyhow!("Simulation failed"));
        }

        if !self.simulator.is_profitable(&sim_result, &opportunity) {
            warn!("Opportunity {} not profitable after gas costs", opportunity.id);
            self.deduplicator.remove(&opportunity.id).await;
            return Err(anyhow::anyhow!("Not profitable"));
        }

        info!(
            "Simulation successful. Expected profit: {}, Gas: {}",
            sim_result.profit, sim_result.gas_used
        );

        // Execute via Flashbots or direct submission
        if let Some(flashbots) = &self.flashbots_client {
            self.execute_via_flashbots(opportunity, flashbots).await
        } else {
            self.execute_direct(opportunity).await
        }
    }

    /// Execute via Flashbots bundle
    async fn execute_via_flashbots(
        &self,
        opportunity: ArbitrageOpportunity,
        flashbots: &FlashbotsRelayClient,
    ) -> Result<ExecutionResult> {
        info!("Executing via Flashbots");

        // Rate limit RPC call
        self.rate_limiter.rpc_limiter.acquire().await;
        let current_block = self.provider.get_block_number().await?.as_u64();
        let target_block = current_block + 1;

        // Build bundle
        let bundle = self
            .bundle_builder
            .build_bundle(vec![opportunity.clone()], target_block)
            .await?;

        // Simulate bundle with Flashbots
        match flashbots.simulate_bundle(&bundle).await {
            Ok(sim) => {
                info!("Flashbots simulation successful: {:?}", sim);
            }
            Err(e) => {
                warn!("Flashbots simulation failed: {}", e);
                return Err(e);
            }
        }

        // Send bundle
        let bundle_hash = flashbots.send_bundle(&bundle).await?;

        info!("Bundle sent successfully: {}", bundle_hash);

        // Monitor for inclusion (simplified - in production, would poll for multiple blocks)
        tokio::time::sleep(tokio::time::Duration::from_secs(15)).await;

        // Create execution result (would need to check actual inclusion)
        let result = ExecutionResult {
            transaction_hash: H256::zero(), // Would get from bundle stats
            success: true,
            profit: opportunity.expected_profit,
            gas_used: opportunity.gas_estimate,
            gas_price: U256::from(self.config.trading.max_gas_price_gwei) * U256::from(1_000_000_000_u64),
            block_number: target_block,
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        };

        self.execution_history.write().await.push(result.clone());

        Ok(result)
    }

    /// Execute via direct transaction submission
    async fn execute_direct(&self, opportunity: ArbitrageOpportunity) -> Result<ExecutionResult> {
        info!("Executing via direct submission");

        let signer = self.wallet_manager.get_signer(self.provider.clone());

        // Build and sign transaction
        let signed_tx = self
            .bundle_builder
            .tx_builder
            .build_arbitrage_tx(&opportunity)
            .await?;

        // Send transaction
        let pending_tx = signer.send_raw_transaction(signed_tx).await?;
        let tx_hash = pending_tx.tx_hash();

        info!("Transaction sent: {:?}", tx_hash);

        // Wait for confirmation
        match pending_tx.await? {
            Some(receipt) => {
                let success = receipt.status == Some(U64::from(1));

                if success {
                    info!("Transaction successful: {:?}", tx_hash);
                } else {
                    error!("Transaction failed: {:?}", tx_hash);
                }

                let result = ExecutionResult {
                    transaction_hash: tx_hash,
                    success,
                    profit: if success { opportunity.expected_profit } else { U256::zero() },
                    gas_used: receipt.gas_used.unwrap_or_default().as_u64(),
                    gas_price: receipt.effective_gas_price.unwrap_or_default(),
                    block_number: receipt.block_number.unwrap_or_default().as_u64(),
                    timestamp: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_secs(),
                };

                self.execution_history.write().await.push(result.clone());

                Ok(result)
            }
            None => Err(anyhow::anyhow!("Transaction receipt not available")),
        }
    }

    /// Get execution history
    #[allow(dead_code)]
    pub async fn get_history(&self) -> Vec<ExecutionResult> {
        self.execution_history.read().await.clone()
    }

    /// Get total profit from successful executions
    #[allow(dead_code)]
    pub async fn get_total_profit(&self) -> U256 {
        let history = self.execution_history.read().await;
        history
            .iter()
            .filter(|r| r.success)
            .fold(U256::zero(), |acc, r| acc + r.profit)
    }
}
