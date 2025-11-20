pub mod tenderly_client;

use anyhow::Result;
use ethers::prelude::*;
use ethers::types::transaction::eip2718::TypedTransaction;
use std::sync::Arc;
use tracing::{debug, info};

use crate::config::Config;
use crate::utils::types::{ArbitrageOpportunity, SimulationResult};

pub use tenderly_client::TenderlyClient;

/// Transaction simulator that tests trades before execution
pub struct Simulator {
    config: Arc<Config>,
    provider: Arc<Provider<Http>>,
    tenderly_client: Option<TenderlyClient>,
}

impl Simulator {
    pub fn new(config: Arc<Config>, provider: Arc<Provider<Http>>) -> Self {
        // Tenderly client can be initialized if API key is provided
        let tenderly_client = None; // TODO: Initialize from config if needed

        Self {
            config,
            provider,
            tenderly_client,
        }
    }

    /// Simulate an arbitrage opportunity
    pub async fn simulate(
        &self,
        opportunity: &ArbitrageOpportunity,
        tx_data: Bytes,
        from: Address,
    ) -> Result<SimulationResult> {
        info!(
            "Simulating arbitrage opportunity: {} via {:?}",
            opportunity.id, opportunity.dex_path
        );

        // Try Tenderly simulation first if available
        if let Some(tenderly) = &self.tenderly_client {
            match self.simulate_with_tenderly(tenderly, opportunity, tx_data.clone(), from).await {
                Ok(result) => return Ok(result),
                Err(e) => {
                    debug!("Tenderly simulation failed, falling back to local: {}", e);
                }
            }
        }

        // Fall back to local fork simulation
        self.simulate_local(opportunity, tx_data, from).await
    }

    /// Simulate using Tenderly API
    async fn simulate_with_tenderly(
        &self,
        tenderly: &TenderlyClient,
        _opportunity: &ArbitrageOpportunity,
        tx_data: Bytes,
        from: Address,
    ) -> Result<SimulationResult> {
        let arb_contract = self.config.get_arb_contract_address()?;

        tenderly
            .simulate_transaction(from, arb_contract, tx_data, U256::zero())
            .await
    }

    /// Simulate using local fork (Anvil/Hardhat)
    async fn simulate_local(
        &self,
        opportunity: &ArbitrageOpportunity,
        tx_data: Bytes,
        from: Address,
    ) -> Result<SimulationResult> {
        let arb_contract = self.config.get_arb_contract_address()?;

        // Build transaction for simulation
        let tx = TransactionRequest::new()
            .from(from)
            .to(arb_contract)
            .data(tx_data)
            .value(U256::zero());

        let typed_tx: TypedTransaction = tx.into();

        // Use eth_call to simulate
        match self.provider.call(&typed_tx, None).await {
            Ok(_) => {
                // Estimate gas
                let gas_estimate = self
                    .provider
                    .estimate_gas(&typed_tx, None)
                    .await
                    .unwrap_or(U256::from(self.config.trading.gas_limit));

                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs();

                Ok(SimulationResult {
                    success: true,
                    profit: opportunity.expected_profit,
                    gas_used: gas_estimate.as_u64(),
                    error_message: None,
                    timestamp,
                })
            }
            Err(e) => {
                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs();

                Ok(SimulationResult {
                    success: false,
                    profit: U256::zero(),
                    gas_used: 0,
                    error_message: Some(e.to_string()),
                    timestamp,
                })
            }
        }
    }

    /// Validate simulation result meets profitability requirements
    pub fn is_profitable(&self, simulation: &SimulationResult, opportunity: &ArbitrageOpportunity) -> bool {
        if !simulation.success {
            return false;
        }

        // Calculate gas cost
        let gas_cost = U256::from(simulation.gas_used)
            * U256::from(self.config.trading.max_gas_price_gwei)
            * U256::from(1_000_000_000_u64); // Convert Gwei to Wei

        // Net profit = expected profit - gas cost
        if simulation.profit <= gas_cost {
            debug!("Simulation profitable but gas cost too high");
            return false;
        }

        let net_profit = simulation.profit - gas_cost;
        let profit_percent = (net_profit.as_u128() as f64 / opportunity.amount_in.as_u128() as f64) * 100.0;

        profit_percent >= self.config.trading.min_profit_percent
    }
}
