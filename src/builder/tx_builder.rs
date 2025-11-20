use anyhow::Result;
use ethers::prelude::*;
use ethers::types::transaction::eip2718::TypedTransaction;
use std::sync::Arc;
use tracing::debug;

use crate::config::Config;
use crate::utils::math::apply_slippage;
use crate::utils::types::ArbitrageOpportunity;

/// Builds and signs transactions for arbitrage execution
pub struct TransactionBuilder {
    config: Arc<Config>,
    signer: Arc<SignerMiddleware<Provider<Http>, LocalWallet>>,
}

impl TransactionBuilder {
    pub fn new(config: Arc<Config>, signer: Arc<SignerMiddleware<Provider<Http>, LocalWallet>>) -> Self {
        Self { config, signer }
    }

    /// Build and sign an arbitrage transaction
    pub async fn build_arbitrage_tx(&self, opportunity: &ArbitrageOpportunity) -> Result<Bytes> {
        debug!("Building transaction for opportunity: {}", opportunity.id);

        // Get arbitrage contract address
        let arb_contract = self.config.get_arb_contract_address()?;

        // Encode the executeArbitrage function call
        let calldata = self.encode_arbitrage_call(opportunity)?;

        // Get current nonce
        let from_address = self.signer.address();
        let nonce = self
            .signer
            .get_transaction_count(from_address, None)
            .await?;

        // Build transaction
        let tx = TransactionRequest::new()
            .to(arb_contract)
            .from(from_address)
            .data(calldata)
            .nonce(nonce)
            .gas(self.config.trading.gas_limit)
            .gas_price(U256::from(self.config.trading.max_gas_price_gwei) * U256::from(1_000_000_000_u64))
            .chain_id(self.config.network.chain_id)
            .value(U256::zero());

        // Sign transaction
        let typed_tx: TypedTransaction = tx.into();
        let signature = self.signer.sign_transaction(&typed_tx, from_address).await?;
        let signed_tx = typed_tx.rlp_signed(&signature);

        Ok(signed_tx)
    }

    /// Encode the arbitrage execution call
    fn encode_arbitrage_call(&self, opportunity: &ArbitrageOpportunity) -> Result<Bytes> {
        // ABI for the executeArbitrage function
        abigen!(
            IArbitrageExecutor,
            r#"[
                function executeArbitrage(address[] calldata tokens, address[] calldata routers, uint256 amountIn, uint256 minAmountOut) external returns (uint256)
            ]"#
        );

        let arb_contract = self.config.get_arb_contract_address()?;
        let contract = IArbitrageExecutor::new(arb_contract, self.signer.clone());

        // Get router addresses from DEX names
        let routers: Vec<Address> = opportunity
            .dex_path
            .iter()
            .filter_map(|dex_name| {
                self.config
                    .trading
                    .dexes
                    .iter()
                    .find(|d| &d.name == dex_name)
                    .and_then(|d| d.router_address.parse().ok())
            })
            .collect();

        // Apply slippage to expected profit
        let slippage_bps = (self.config.trading.slippage_tolerance * 10000.0) as u64;
        let min_amount_out = opportunity.amount_in + apply_slippage(opportunity.expected_profit, slippage_bps);

        // Build function call
        let call = contract.execute_arbitrage(
            opportunity.token_path.clone(),
            routers,
            opportunity.amount_in,
            min_amount_out,
        );

        Ok(call.calldata().unwrap())
    }

    /// Build a raw transaction without signing (for bundle simulation)
    pub async fn build_unsigned_tx(&self, opportunity: &ArbitrageOpportunity) -> Result<TypedTransaction> {
        let arb_contract = self.config.get_arb_contract_address()?;
        let calldata = self.encode_arbitrage_call(opportunity)?;
        let from_address = self.signer.address();

        let nonce = self
            .signer
            .get_transaction_count(from_address, None)
            .await?;

        let tx = TransactionRequest::new()
            .to(arb_contract)
            .from(from_address)
            .data(calldata)
            .nonce(nonce)
            .gas(self.config.trading.gas_limit)
            .gas_price(U256::from(self.config.trading.max_gas_price_gwei) * U256::from(1_000_000_000_u64))
            .chain_id(self.config.network.chain_id)
            .value(U256::zero());

        Ok(tx.into())
    }
}
