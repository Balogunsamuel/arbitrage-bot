use ethers::types::{Address, U256, H256};
use serde::{Deserialize, Serialize};

/// Represents a liquidity pool pair
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct PoolPair {
    pub token0: Address,
    pub token1: Address,
    pub pool_address: Address,
    pub dex_name: String,
}

/// Pool reserves snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolReserves {
    pub reserve0: U256,
    pub reserve1: U256,
    pub block_number: u64,
    pub timestamp: u64,
}

/// Represents a DEX (Decentralized Exchange)
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Dex {
    pub name: String,
    pub router: Address,
    pub factory: Address,
    pub fee_bps: u64, // Fee in basis points (e.g., 30 = 0.3%)
}

/// Arbitrage opportunity data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArbitrageOpportunity {
    pub id: String,
    pub strategy: ArbStrategy,
    pub token_path: Vec<Address>,
    pub dex_path: Vec<String>,
    pub amount_in: U256,
    pub expected_profit: U256,
    pub profit_usd: f64,
    pub profit_percent: f64,
    pub gas_estimate: u64,
    pub timestamp: u64,
    pub block_number: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ArbStrategy {
    TwoLeg,      // A -> B -> A
    Triangular,  // A -> B -> C -> A (future)
}

/// Result of a simulation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationResult {
    pub success: bool,
    pub profit: U256,
    pub gas_used: u64,
    pub error_message: Option<String>,
    pub timestamp: u64,
}

/// Execution result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub transaction_hash: H256,
    pub success: bool,
    pub profit: U256,
    pub gas_used: u64,
    pub gas_price: U256,
    pub block_number: u64,
    pub timestamp: u64,
}

/// Trade path for arbitrage
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TradePath {
    pub pools: Vec<PoolPair>,
    pub tokens: Vec<Address>,
    pub reserves: Vec<PoolReserves>,
}

/// Flashbots bundle
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bundle {
    pub transactions: Vec<String>, // Signed raw transactions
    pub block_number: u64,
    pub min_timestamp: Option<u64>,
    pub max_timestamp: Option<u64>,
}

/// Token metadata
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub address: Address,
    pub symbol: String,
    pub decimals: u8,
    pub name: String,
}

impl PoolPair {
    pub fn new(token0: Address, token1: Address, pool_address: Address, dex_name: String) -> Self {
        Self {
            token0,
            token1,
            pool_address,
            dex_name,
        }
    }

    /// Get the sorted token addresses (token0 < token1)
    #[allow(dead_code)]
    pub fn sorted_tokens(&self) -> (Address, Address) {
        if self.token0 < self.token1 {
            (self.token0, self.token1)
        } else {
            (self.token1, self.token0)
        }
    }
}

impl ArbitrageOpportunity {
    pub fn new(
        strategy: ArbStrategy,
        token_path: Vec<Address>,
        dex_path: Vec<String>,
        amount_in: U256,
        expected_profit: U256,
        profit_usd: f64,
        block_number: u64,
    ) -> Self {
        let profit_percent = if !amount_in.is_zero() {
            (expected_profit.as_u128() as f64 / amount_in.as_u128() as f64) * 100.0
        } else {
            0.0
        };

        let id = format!(
            "{:x}_{}_{}",
            token_path[0],
            dex_path.join("_"),
            block_number
        );

        Self {
            id,
            strategy,
            token_path,
            dex_path,
            amount_in,
            expected_profit,
            profit_usd,
            profit_percent,
            gas_estimate: 0,
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            block_number,
        }
    }
}
