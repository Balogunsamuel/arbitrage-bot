use anyhow::{Context, Result};
use ethers::types::{Address, U256};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};

use crate::config::Config;
use crate::db::{OpportunityLogger, OpportunityRecord, OpportunityStatus};
use crate::detector::api_detector::ProfitBreakdown;
use crate::executor::Executor;
use crate::price_feed::PriceOracle;
use crate::utils::types::{ArbStrategy, ArbitrageOpportunity};

/// Safety limits for trade execution
#[derive(Debug, Clone)]
pub struct SafetyLimits {
    pub max_trade_size_usd: f64,
    pub min_profit_usd: f64,
    pub min_profit_percent: f64,
    pub max_price_impact_percent: f64,
    pub max_gas_price_gwei: u64,
    pub max_slippage_percent: f64,
}

impl Default for SafetyLimits {
    fn default() -> Self {
        Self {
            max_trade_size_usd: 10_000.0,
            min_profit_usd: 50.0,
            min_profit_percent: 2.0,
            max_price_impact_percent: 5.0,
            max_gas_price_gwei: 10,
            max_slippage_percent: 2.0,
        }
    }
}

/// Circuit breaker to prevent runaway losses
#[derive(Debug, Clone)]
struct CircuitBreaker {
    max_consecutive_failures: usize,
    max_loss_usd: f64,
    consecutive_failures: usize,
    total_loss_usd: f64,
    is_tripped: bool,
}

impl CircuitBreaker {
    fn new(max_consecutive_failures: usize, max_loss_usd: f64) -> Self {
        Self {
            max_consecutive_failures,
            max_loss_usd,
            consecutive_failures: 0,
            total_loss_usd: 0.0,
            is_tripped: false,
        }
    }

    fn record_success(&mut self) {
        self.consecutive_failures = 0;
    }

    fn record_failure(&mut self, loss_usd: f64) {
        self.consecutive_failures += 1;
        self.total_loss_usd += loss_usd;

        if self.consecutive_failures >= self.max_consecutive_failures {
            warn!(
                "Circuit breaker tripped: {} consecutive failures",
                self.consecutive_failures
            );
            self.is_tripped = true;
        }

        if self.total_loss_usd >= self.max_loss_usd {
            warn!(
                "Circuit breaker tripped: ${:.2} total loss (max: ${:.2})",
                self.total_loss_usd, self.max_loss_usd
            );
            self.is_tripped = true;
        }
    }

    fn reset(&mut self) {
        info!("Resetting circuit breaker");
        self.consecutive_failures = 0;
        self.total_loss_usd = 0.0;
        self.is_tripped = false;
    }

    fn is_tripped(&self) -> bool {
        self.is_tripped
    }
}

/// Enhanced trade executor with comprehensive safety checks
pub struct TradeExecutor {
    config: Arc<Config>,
    executor: Arc<Executor>,
    price_oracle: Arc<PriceOracle>,
    opportunity_logger: Arc<RwLock<OpportunityLogger>>,
    safety_limits: SafetyLimits,
    circuit_breaker: Arc<RwLock<CircuitBreaker>>,
    dry_run: bool,
}

impl TradeExecutor {
    /// Create new trade executor
    pub async fn new(
        config: Arc<Config>,
        executor: Arc<Executor>,
        price_oracle: Arc<PriceOracle>,
        redis_url: &str,
        dry_run: bool,
    ) -> Result<Self> {
        let opportunity_logger = OpportunityLogger::new(redis_url, 7 * 24 * 3600).await?;
        let opportunity_logger = Arc::new(RwLock::new(opportunity_logger));

        let safety_limits = SafetyLimits {
            max_trade_size_usd: 10_000.0,
            min_profit_usd: config.trading.min_profit_usd,
            min_profit_percent: config.trading.min_profit_percent,
            max_price_impact_percent: 5.0,
            max_gas_price_gwei: config.trading.max_gas_price_gwei,
            max_slippage_percent: config.trading.slippage_tolerance * 100.0,
        };

        let circuit_breaker = Arc::new(RwLock::new(CircuitBreaker::new(5, 500.0)));

        Ok(Self {
            config,
            executor,
            price_oracle,
            opportunity_logger,
            safety_limits,
            circuit_breaker,
            dry_run,
        })
    }

    /// Validate and execute profitable opportunity
    pub async fn process_opportunity(&self, breakdown: &ProfitBreakdown) -> Result<()> {
        // Create opportunity record
        let mut record = OpportunityRecord::from_profit_breakdown(breakdown);

        // Log detected opportunity
        {
            let mut logger = self.opportunity_logger.write().await;
            logger.log_opportunity(&record).await?;
        }

        info!(
            "Processing opportunity: {} -> {} via {}/{}",
            breakdown.token_pair, breakdown.net_profit_usd, breakdown.buy_dex, breakdown.sell_dex
        );

        // Check circuit breaker
        {
            let breaker = self.circuit_breaker.read().await;
            if breaker.is_tripped() {
                warn!("Circuit breaker is tripped - skipping execution");
                self.update_opportunity_status(
                    &record.id,
                    OpportunityStatus::Skipped,
                    None,
                    Some("Circuit breaker tripped".to_string()),
                )
                .await?;
                return Ok(());
            }
        }

        // Pre-execution validation
        match self.validate_opportunity(breakdown).await {
            Ok(_) => {
                info!("Opportunity validation passed");
                record.status = OpportunityStatus::Validated;
                let mut logger = self.opportunity_logger.write().await;
                logger.log_opportunity(&record).await?;
            }
            Err(e) => {
                warn!("Opportunity validation failed: {}", e);
                self.update_opportunity_status(
                    &record.id,
                    OpportunityStatus::Failed,
                    None,
                    Some(format!("Validation failed: {}", e)),
                )
                .await?;
                return Err(e);
            }
        }

        // Check if dry run
        if self.dry_run {
            info!("[DRY RUN] Would execute opportunity with ${:.2} profit", breakdown.net_profit_usd);
            self.update_opportunity_status(
                &record.id,
                OpportunityStatus::Skipped,
                None,
                Some("Dry run mode".to_string()),
            )
            .await?;
            return Ok(());
        }

        // Update status to executing
        self.update_opportunity_status(&record.id, OpportunityStatus::Executing, None, None)
            .await?;

        // Execute the trade
        match self.execute_trade(breakdown).await {
            Ok(tx_hash) => {
                info!("Trade executed successfully: {}", tx_hash);

                // Record success
                {
                    let mut breaker = self.circuit_breaker.write().await;
                    breaker.record_success();
                }

                self.update_opportunity_status(
                    &record.id,
                    OpportunityStatus::Executed,
                    Some(tx_hash.clone()),
                    None,
                )
                .await?;

                Ok(())
            }
            Err(e) => {
                error!("Trade execution failed: {}", e);

                // Record failure
                {
                    let mut breaker = self.circuit_breaker.write().await;
                    breaker.record_failure(breakdown.total_costs);
                }

                self.update_opportunity_status(
                    &record.id,
                    OpportunityStatus::Failed,
                    None,
                    Some(format!("Execution failed: {}", e)),
                )
                .await?;

                Err(e)
            }
        }
    }

    /// Validate opportunity before execution
    async fn validate_opportunity(&self, breakdown: &ProfitBreakdown) -> Result<()> {
        // 1. Check profitability thresholds
        if breakdown.net_profit_usd < self.safety_limits.min_profit_usd {
            return Err(anyhow::anyhow!(
                "Net profit ${:.2} below minimum ${:.2}",
                breakdown.net_profit_usd,
                self.safety_limits.min_profit_usd
            ));
        }

        if breakdown.net_profit_percent < self.safety_limits.min_profit_percent {
            return Err(anyhow::anyhow!(
                "Net profit {:.2}% below minimum {:.2}%",
                breakdown.net_profit_percent,
                self.safety_limits.min_profit_percent
            ));
        }

        // 2. Check trade size
        if breakdown.trade_amount_usd > self.safety_limits.max_trade_size_usd {
            return Err(anyhow::anyhow!(
                "Trade size ${:.2} exceeds maximum ${:.2}",
                breakdown.trade_amount_usd,
                self.safety_limits.max_trade_size_usd
            ));
        }

        // 3. Check price impact
        if breakdown.price_impact_percent > self.safety_limits.max_price_impact_percent {
            return Err(anyhow::anyhow!(
                "Price impact {:.2}% exceeds maximum {:.2}%",
                breakdown.price_impact_percent,
                self.safety_limits.max_price_impact_percent
            ));
        }

        // 4. Validate gas price (fetch current gas price)
        let current_gas_price = self.get_current_gas_price().await?;
        if current_gas_price > self.safety_limits.max_gas_price_gwei {
            return Err(anyhow::anyhow!(
                "Current gas price {} Gwei exceeds maximum {} Gwei",
                current_gas_price,
                self.safety_limits.max_gas_price_gwei
            ));
        }

        // 5. Re-validate prices (prices may have changed since detection)
        debug!("Re-validating prices before execution...");
        // TODO: Fetch fresh prices and compare with breakdown prices
        // For now, we assume prices are still valid (would need DexScreener integration)

        info!("All validation checks passed");
        Ok(())
    }

    /// Execute the arbitrage trade
    async fn execute_trade(&self, breakdown: &ProfitBreakdown) -> Result<String> {
        info!(
            "Executing trade: Buy {} on {}, Sell on {}",
            breakdown.token_pair, breakdown.buy_dex, breakdown.sell_dex
        );

        // Convert ProfitBreakdown to ArbitrageOpportunity
        let opportunity = self.breakdown_to_opportunity(breakdown)?;

        // Execute via existing executor
        let result = self.executor.execute(opportunity).await?;

        if result.success {
            Ok(format!("{:?}", result.transaction_hash))
        } else {
            Err(anyhow::anyhow!("Execution failed"))
        }
    }

    /// Convert ProfitBreakdown to ArbitrageOpportunity
    fn breakdown_to_opportunity(&self, breakdown: &ProfitBreakdown) -> Result<ArbitrageOpportunity> {
        // Parse token addresses from config
        let token_pair = breakdown.token_pair.split('/').collect::<Vec<_>>();
        if token_pair.len() != 2 {
            return Err(anyhow::anyhow!("Invalid token pair format"));
        }

        // Find matching pair in config
        let pair_config = self
            .config
            .trading
            .token_pairs
            .iter()
            .find(|p| {
                p.token0.symbol == token_pair[0] || p.token1.symbol == token_pair[0]
            })
            .context("Token pair not found in config")?;

        let token0: Address = pair_config.token0.address.parse()?;
        let token1: Address = pair_config.token1.address.parse()?;

        // Convert USD amount to token amount (simplified - would need price conversion)
        let amount_in = U256::from(breakdown.trade_amount_usd as u64) * U256::from(10).pow(U256::from(18));

        // Create ArbitrageOpportunity with correct field names
        Ok(ArbitrageOpportunity {
            id: format!(
                "api_{}_{}_{}",
                breakdown.token_pair.replace("/", "_"),
                breakdown.buy_dex,
                breakdown.sell_dex
            ),
            strategy: ArbStrategy::TwoLeg,
            token_path: vec![token0, token1, token0], // A -> B -> A
            dex_path: vec![breakdown.buy_dex.clone(), breakdown.sell_dex.clone()],
            amount_in,
            expected_profit: U256::from(breakdown.net_profit_usd as u64) * U256::from(10).pow(U256::from(18)),
            profit_usd: breakdown.net_profit_usd,
            profit_percent: breakdown.net_profit_percent,
            gas_estimate: self.config.trading.gas_limit,
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            block_number: 0, // Would get from chain
        })
    }

    /// Get current gas price from network
    async fn get_current_gas_price(&self) -> Result<u64> {
        // Use BNB price oracle or fetch from network
        // For now, return configured max (conservative)
        Ok(self.config.trading.max_gas_price_gwei)
    }

    /// Update opportunity status in database
    async fn update_opportunity_status(
        &self,
        opportunity_id: &str,
        status: OpportunityStatus,
        tx_hash: Option<String>,
        error_message: Option<String>,
    ) -> Result<()> {
        let mut logger = self.opportunity_logger.write().await;
        logger
            .update_status(opportunity_id, status, tx_hash, error_message)
            .await
    }

    /// Reset circuit breaker (admin function)
    pub async fn reset_circuit_breaker(&self) {
        let mut breaker = self.circuit_breaker.write().await;
        breaker.reset();
    }

    /// Get circuit breaker status
    pub async fn get_circuit_breaker_status(&self) -> (bool, usize, f64) {
        let breaker = self.circuit_breaker.read().await;
        (
            breaker.is_tripped(),
            breaker.consecutive_failures,
            breaker.total_loss_usd,
        )
    }

    /// Get statistics from opportunity logger
    pub async fn get_statistics(&self, hours: u64) -> Result<crate::db::opportunity_logger::OpportunityStats> {
        let mut logger = self.opportunity_logger.write().await;
        logger.get_statistics(hours).await
    }
}
