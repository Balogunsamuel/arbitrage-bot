use anyhow::{Context, Result};
use ethers::prelude::*;
use ethers::types::transaction::eip2718::TypedTransaction;
use std::str::FromStr;
use std::sync::Arc;

use crate::config::Config;

/// Manages wallet and signing operations
pub struct WalletManager {
    wallet: LocalWallet,
}

impl WalletManager {
    /// Create a new wallet manager from config
    pub fn new(config: Arc<Config>) -> Result<Self> {
        let private_key = &config.wallet.private_key;

        // Parse private key (with or without 0x prefix)
        let key_str = if private_key.starts_with("0x") {
            &private_key[2..]
        } else {
            private_key
        };

        let wallet = LocalWallet::from_str(key_str)
            .context("Failed to parse private key")?
            .with_chain_id(config.network.chain_id);

        Ok(Self { wallet })
    }

    /// Get signer middleware
    pub fn get_signer(
        &self,
        provider: Arc<Provider<Http>>,
    ) -> Arc<SignerMiddleware<Provider<Http>, LocalWallet>> {
        Arc::new(SignerMiddleware::new((*provider).clone(), self.wallet.clone()))
    }

    /// Get wallet address
    pub fn address(&self) -> Address {
        self.wallet.address()
    }

    /// Sign a message
    #[allow(dead_code)]
    pub async fn sign_message(&self, message: &[u8]) -> Result<Signature> {
        Ok(self.wallet.sign_message(message).await?)
    }

    /// Sign a transaction
    #[allow(dead_code)]
    pub async fn sign_transaction(&self, tx: &TypedTransaction) -> Result<Signature> {
        Ok(self.wallet.sign_transaction(tx).await?)
    }

    /// Get wallet chain ID
    #[allow(dead_code)]
    pub fn chain_id(&self) -> u64 {
        self.wallet.chain_id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wallet_creation() {
        // Test with a known private key (not for production use!)
        std::env::set_var("PRIVATE_KEY", "0x1234567890123456789012345678901234567890123456789012345678901234");

        let config = Config::from_file("config.toml");
        // Test would validate wallet creation
    }
}
