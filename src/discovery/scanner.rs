/// DEX Factory Scanner
///
/// Scans Uniswap V2-compatible DEX factories to discover new token pairs

use anyhow::{Result, Context};
use ethers::{
    abi::Abi,
    contract::Contract,
    providers::{Http, Provider},
    types::{Address, U256},
};
use std::sync::Arc;
use std::str::FromStr;
use tracing::{debug, warn};

use crate::config::DexConfig;
use super::DiscoveredPairInfo;

/// Scanner for discovering new pairs across DEX factories
#[allow(dead_code)]
pub struct DexScanner {
    dex_configs: Vec<DexConfig>,
    base_token_address: Address,
    provider: Arc<Provider<Http>>,
}

impl DexScanner {
    pub fn new(
        dex_configs: Vec<DexConfig>,
        base_token_address: String,
        provider: Arc<Provider<Http>>,
    ) -> Self {
        let base_token = Address::from_str(&base_token_address)
            .expect("Invalid base token address");

        Self {
            dex_configs,
            base_token_address: base_token,
            provider,
        }
    }

    /// Scan all configured DEX factories for new pairs
    pub async fn scan_all_dexes(&self) -> Result<Vec<DiscoveredPairInfo>> {
        let mut all_pairs = Vec::new();

        for dex_config in &self.dex_configs {
            match self.scan_dex_factory(dex_config).await {
                Ok(pairs) => {
                    debug!(
                        "DEX {} returned {} pairs",
                        dex_config.name,
                        pairs.len()
                    );
                    all_pairs.extend(pairs);
                }
                Err(e) => {
                    warn!(
                        "Failed to scan DEX {}: {}",
                        dex_config.name, e
                    );
                }
            }
        }

        Ok(all_pairs)
    }

    /// Scan a single DEX factory for WBNB pairs
    async fn scan_dex_factory(&self, dex_config: &DexConfig) -> Result<Vec<DiscoveredPairInfo>> {
        let factory_address = Address::from_str(&dex_config.factory_address)
            .context("Invalid factory address")?;

        // Uniswap V2 Factory ABI (minimal - just what we need)
        let factory_abi: Abi = serde_json::from_str(FACTORY_ABI)
            .context("Failed to parse factory ABI")?;

        let factory = Contract::new(
            factory_address,
            factory_abi,
            self.provider.clone(),
        );

        // Get total number of pairs from factory
        let all_pairs_length: U256 = factory
            .method::<_, U256>("allPairsLength", ())?
            .call()
            .await
            .context("Failed to get allPairsLength")?;

        let pair_count = all_pairs_length.as_u64();
        debug!(
            "DEX {} has {} total pairs",
            dex_config.name, pair_count
        );

        // For efficiency, only scan recent pairs (last 100)
        // This avoids scanning thousands of old pairs on each cycle
        let start_index = if pair_count > 100 { pair_count - 100 } else { 0 };

        let mut discovered_pairs = Vec::new();

        for i in start_index..pair_count {
            match self.check_pair_at_index(&factory, i, dex_config).await {
                Ok(Some(pair_info)) => {
                    discovered_pairs.push(pair_info);
                }
                Ok(None) => {
                    // Pair doesn't match criteria, skip
                }
                Err(e) => {
                    warn!(
                        "Error checking pair {} on {}: {}",
                        i, dex_config.name, e
                    );
                }
            }
        }

        Ok(discovered_pairs)
    }

    /// Check if a pair at a given index is a WBNB pair
    async fn check_pair_at_index(
        &self,
        factory: &Contract<Provider<Http>>,
        index: u64,
        dex_config: &DexConfig,
    ) -> Result<Option<DiscoveredPairInfo>> {
        // Get pair address from factory
        let pair_address: Address = factory
            .method::<_, Address>("allPairs", U256::from(index))?
            .call()
            .await
            .context("Failed to get pair address")?;

        // Get pair contract
        let pair_abi: Abi = serde_json::from_str(PAIR_ABI)
            .context("Failed to parse pair ABI")?;

        let pair = Contract::new(
            pair_address,
            pair_abi,
            self.provider.clone(),
        );

        // Get token0 and token1
        let token0: Address = pair.method("token0", ())?.call().await?;
        let token1: Address = pair.method("token1", ())?.call().await?;

        // Check if one of the tokens is WBNB
        let other_token = if token0 == self.base_token_address {
            token1
        } else if token1 == self.base_token_address {
            token0
        } else {
            // Neither token is WBNB, skip
            return Ok(None);
        };

        // Get reserves to calculate liquidity
        let reserves: (U256, U256, u32) = pair
            .method("getReserves", ())?
            .call()
            .await?;

        let (reserve0, reserve1, _timestamp) = reserves;

        // Calculate WBNB reserve
        let wbnb_reserve = if token0 == self.base_token_address {
            reserve0
        } else {
            reserve1
        };

        // Simple liquidity estimation: WBNB reserve * 2 (assuming balanced pool)
        // Convert from wei to ether and multiply by ~$600 (approximate BNB price)
        let wbnb_amount = wbnb_reserve.as_u128() as f64 / 1e18;
        let liquidity_usd = wbnb_amount * 600.0 * 2.0;  // Rough estimate

        // Get token metadata
        let token_info = self.get_token_info(other_token).await?;

        Ok(Some(DiscoveredPairInfo {
            token_address: format!("{:?}", other_token),
            token_symbol: token_info.symbol,
            decimals: token_info.decimals,
            liquidity_usd,
            volume_24h_usd: None,  // Would need external API for this
            dex_name: dex_config.name.clone(),
        }))
    }

    /// Get token metadata (symbol, decimals)
    async fn get_token_info(&self, token_address: Address) -> Result<TokenInfo> {
        let token_abi: Abi = serde_json::from_str(ERC20_ABI)
            .context("Failed to parse ERC20 ABI")?;

        let token = Contract::new(
            token_address,
            token_abi,
            self.provider.clone(),
        );

        // Try to get symbol (may fail for non-standard tokens)
        let symbol: String = token
            .method("symbol", ())?
            .call()
            .await
            .unwrap_or_else(|_| "UNKNOWN".to_string());

        // Try to get decimals
        let decimals: u8 = token
            .method("decimals", ())?
            .call()
            .await
            .unwrap_or(18);

        Ok(TokenInfo { symbol, decimals })
    }
}

#[allow(dead_code)]
struct TokenInfo {
    symbol: String,
    decimals: u8,
}

// Minimal Uniswap V2 Factory ABI
#[allow(dead_code)]
const FACTORY_ABI: &str = r#"
[
  {
    "constant": true,
    "inputs": [{"name": "", "type": "uint256"}],
    "name": "allPairs",
    "outputs": [{"name": "", "type": "address"}],
    "type": "function"
  },
  {
    "constant": true,
    "inputs": [],
    "name": "allPairsLength",
    "outputs": [{"name": "", "type": "uint256"}],
    "type": "function"
  }
]
"#;

// Minimal Uniswap V2 Pair ABI
#[allow(dead_code)]
const PAIR_ABI: &str = r#"
[
  {
    "constant": true,
    "inputs": [],
    "name": "token0",
    "outputs": [{"name": "", "type": "address"}],
    "type": "function"
  },
  {
    "constant": true,
    "inputs": [],
    "name": "token1",
    "outputs": [{"name": "", "type": "address"}],
    "type": "function"
  },
  {
    "constant": true,
    "inputs": [],
    "name": "getReserves",
    "outputs": [
      {"name": "_reserve0", "type": "uint112"},
      {"name": "_reserve1", "type": "uint112"},
      {"name": "_blockTimestampLast", "type": "uint32"}
    ],
    "type": "function"
  }
]
"#;

// Minimal ERC20 ABI
#[allow(dead_code)]
const ERC20_ABI: &str = r#"
[
  {
    "constant": true,
    "inputs": [],
    "name": "symbol",
    "outputs": [{"name": "", "type": "string"}],
    "type": "function"
  },
  {
    "constant": true,
    "inputs": [],
    "name": "decimals",
    "outputs": [{"name": "", "type": "uint8"}],
    "type": "function"
  },
  {
    "constant": true,
    "inputs": [],
    "name": "totalSupply",
    "outputs": [{"name": "", "type": "uint256"}],
    "type": "function"
  }
]
"#;
