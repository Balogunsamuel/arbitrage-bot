pub mod tx_builder;

use anyhow::Result;
use ethers::prelude::*;
use std::sync::Arc;

use crate::config::Config;
use crate::utils::types::{ArbitrageOpportunity, Bundle};

pub use tx_builder::TransactionBuilder;

/// Bundle builder for Flashbots
pub struct BundleBuilder {
    #[allow(dead_code)]
    config: Arc<Config>,
    pub tx_builder: TransactionBuilder,
}

impl BundleBuilder {
    pub fn new(config: Arc<Config>, signer: Arc<SignerMiddleware<Provider<Http>, LocalWallet>>) -> Self {
        let tx_builder = TransactionBuilder::new(config.clone(), signer);

        Self { config, tx_builder }
    }

    /// Build a Flashbots bundle from arbitrage opportunities
    pub async fn build_bundle(
        &self,
        opportunities: Vec<ArbitrageOpportunity>,
        target_block: u64,
    ) -> Result<Bundle> {
        let mut signed_txs = Vec::new();

        for opp in opportunities {
            let signed_tx = self.tx_builder.build_arbitrage_tx(&opp).await?;
            signed_txs.push(format!("0x{}", hex::encode(signed_tx)));
        }

        Ok(Bundle {
            transactions: signed_txs,
            block_number: target_block,
            min_timestamp: None,
            max_timestamp: None,
        })
    }

    /// Build a multi-transaction bundle for complex strategies
    #[allow(dead_code)]
    pub async fn build_multi_tx_bundle(
        &self,
        opportunities: Vec<ArbitrageOpportunity>,
        target_block: u64,
    ) -> Result<Bundle> {
        // For future complex strategies (e.g., setup + arb + cleanup)
        self.build_bundle(opportunities, target_block).await
    }
}
