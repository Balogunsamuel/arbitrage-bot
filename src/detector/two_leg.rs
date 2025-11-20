use anyhow::Result;
use ethers::types::{Address, U256};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::warn;

use crate::config::Config;
use crate::utils::math::calculate_two_leg_profit;
use crate::utils::types::{ArbStrategy, ArbitrageOpportunity, PoolPair, PoolReserves};
use crate::utils::u256_to_f64;

/// Detector for two-leg arbitrage opportunities (A -> B -> A)
#[derive(Clone)]
pub struct TwoLegDetector {
    config: Arc<Config>,
    pool_states: Arc<RwLock<HashMap<PoolPair, PoolReserves>>>,
}

impl TwoLegDetector {
    pub fn new(
        config: Arc<Config>,
        pool_states: Arc<RwLock<HashMap<PoolPair, PoolReserves>>>,
    ) -> Self {
        Self {
            config,
            pool_states,
        }
    }

    /// Detect two-leg arbitrage opportunities across all configured pairs and DEXes
    pub async fn detect(&self) -> Result<Vec<ArbitrageOpportunity>> {
        let mut opportunities = Vec::new();
        let states = self.pool_states.read().await;

        // For each token pair, check arbitrage between DEXes
        for pair_config in &self.config.trading.token_pairs {
            let token0: Address = pair_config.token0.address.parse()?;
            let token1: Address = pair_config.token1.address.parse()?;

            // Get all pools for this token pair across different DEXes
            let pools_for_pair: Vec<(&PoolPair, &PoolReserves)> = states
                .iter()
                .filter(|(pool, _)| {
                    (pool.token0 == token0 && pool.token1 == token1)
                        || (pool.token0 == token1 && pool.token1 == token0)
                })
                .collect();

            if pools_for_pair.len() < 2 {
                continue; // Need at least 2 DEXes for arbitrage
            }

            // Log prices across DEXes for this pair with prominent formatting
            warn!(""); // Blank line for visibility
            warn!("========================================");
            warn!("  {} / {} PRICES", pair_config.token0.symbol, pair_config.token1.symbol);
            warn!("========================================");

            let mut prices: Vec<(String, f64)> = Vec::new();

            for (pool, reserves) in &pools_for_pair {
                // Always normalize: get reserves where token0 from config is the input
                let (r0, r1) = if pool.token0 == token0 {
                    (reserves.reserve0, reserves.reserve1)
                } else {
                    (reserves.reserve1, reserves.reserve0)
                };

                // Skip pools with zero reserves
                if r0.is_zero() || r1.is_zero() {
                    continue;
                }

                // Calculate price (how much token1 per 1 token0)
                let r0_human = u256_to_f64(r0, pair_config.token0.decimals);
                let r1_human = u256_to_f64(r1, pair_config.token1.decimals);
                let mut price = r1_human / r0_human;

                // If price is unrealistic (< 1 for WBNB/stablecoin pairs), it's likely inverted
                // WBNB should be worth hundreds of dollars, not fractions of a cent
                // So if we get a tiny price, invert it to get the correct value
                if price < 1.0 {
                    price = 1.0 / price;
                }

                // Skip if still unrealistic after inversion attempt
                if price < 1.0 || price > 100000.0 {
                    warn!("  {} --> SKIPPING (unrealistic price after inversion: {:.6} {} per {})",
                        pool.dex_name,
                        price,
                        pair_config.token1.symbol,
                        pair_config.token0.symbol
                    );
                    continue;
                }

                warn!("  {} --> {:.6} {} per {}",
                    pool.dex_name,
                    price,
                    pair_config.token1.symbol,
                    pair_config.token0.symbol
                );

                prices.push((pool.dex_name.clone(), price));
            }

            // Calculate and show price differences
            if prices.len() >= 2 {
                let max_price = prices.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap();
                let min_price = prices.iter().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap();
                let diff = max_price.1 - min_price.1;
                let diff_percent = if min_price.1 > 0.0 {
                    (diff / min_price.1) * 100.0
                } else {
                    0.0
                };

                warn!("----------------------------------------");
                warn!("  PRICE DIFFERENCE: {:.6} ({:.3}%)", diff, diff_percent);
                warn!("  Highest: {} ({:.6})", max_price.0, max_price.1);
                warn!("  Lowest:  {} ({:.6})", min_price.0, min_price.1);
                warn!("========================================");
            }

            // Check all DEX pairs
            for i in 0..pools_for_pair.len() {
                for j in 0..pools_for_pair.len() {
                    if i == j {
                        continue;
                    }

                    let (pool1, reserves1) = pools_for_pair[i];
                    let (pool2, reserves2) = pools_for_pair[j];

                    // Find DEX configs
                    let dex1_config = self.config.trading.dexes.iter()
                        .find(|d| d.name == pool1.dex_name);
                    let dex2_config = self.config.trading.dexes.iter()
                        .find(|d| d.name == pool2.dex_name);

                    if dex1_config.is_none() || dex2_config.is_none() {
                        continue;
                    }

                    let dex1_config = dex1_config.unwrap();
                    let dex2_config = dex2_config.unwrap();

                    // Determine token order for each pool
                    let (r0_dex1, r1_dex1) = if pool1.token0 == token0 {
                        (reserves1.reserve0, reserves1.reserve1)
                    } else {
                        (reserves1.reserve1, reserves1.reserve0)
                    };

                    let (r1_dex2, r0_dex2) = if pool2.token0 == token0 {
                        (reserves2.reserve0, reserves2.reserve1)
                    } else {
                        (reserves2.reserve1, reserves2.reserve0)
                    };

                    // Skip pools with zero or unrealistic reserves
                    if r0_dex1.is_zero() || r1_dex1.is_zero() || r0_dex2.is_zero() || r1_dex2.is_zero() {
                        continue;
                    }

                    // Price sanity check - calculate prices and ensure they're realistic
                    let price1 = u256_to_f64(r1_dex1, pair_config.token1.decimals) /
                                 u256_to_f64(r0_dex1, pair_config.token0.decimals);
                    let price2 = u256_to_f64(r1_dex2, pair_config.token1.decimals) /
                                 u256_to_f64(r0_dex2, pair_config.token0.decimals);

                    if price1 < 0.01 || price1 > 100000.0 || price2 < 0.01 || price2 > 100000.0 {
                        continue; // Skip unrealistic prices
                    }

                    // Try multiple input amounts to find optimal
                    let test_amounts = self.generate_test_amounts(r0_dex1, pair_config.token0.decimals);

                    for amount_in in test_amounts {
                        if let Some(opp) = self.check_arbitrage(
                            amount_in,
                            r0_dex1,
                            r1_dex1,
                            r0_dex2,
                            r1_dex2,
                            dex1_config.fee_bps,
                            dex2_config.fee_bps,
                            token0,
                            token1,
                            &pool1.dex_name,
                            &pool2.dex_name,
                            reserves1.block_number,
                            pair_config.token0.decimals,
                        ) {
                            opportunities.push(opp);
                        }
                    }
                }
            }
        }

        // Filter opportunities by profitability thresholds
        opportunities.retain(|opp| {
            opp.profit_percent >= self.config.trading.min_profit_percent
                && opp.profit_usd >= self.config.trading.min_profit_usd
        });

        Ok(opportunities)
    }

    /// Check if arbitrage is profitable for given parameters
    fn check_arbitrage(
        &self,
        amount_in: U256,
        reserve0_dex1: U256,
        reserve1_dex1: U256,
        reserve0_dex2: U256,
        reserve1_dex2: U256,
        fee_bps_dex1: u64,
        fee_bps_dex2: u64,
        token0: Address,
        token1: Address,
        dex1_name: &str,
        dex2_name: &str,
        block_number: u64,
        decimals: u8,
    ) -> Option<ArbitrageOpportunity> {
        // Calculate profit using two-leg formula
        let profit = calculate_two_leg_profit(
            amount_in,
            reserve0_dex1,
            reserve1_dex1,
            reserve0_dex2,
            reserve1_dex2,
            fee_bps_dex1,
            fee_bps_dex2,
        )?;

        if profit.is_zero() {
            return None;
        }

        let profit_percent = (profit.as_u128() as f64 / amount_in.as_u128() as f64) * 100.0;

        // CRITICAL: Filter out unrealistic profit percentages (likely bad data)
        // Real arbitrage opportunities are typically < 5% profit, rarely > 10%
        // Anything above 100% is almost certainly a data error or manipulation
        if profit_percent > 100.0 {
            return None; // Skip unrealistic opportunities
        }

        // Also filter out profits that are too small to be meaningful
        if profit_percent < 0.01 {
            return None;
        }

        // Rough USD estimate (would need price oracle in production)
        let profit_usd = u256_to_f64(profit, decimals);

        // Additional sanity check on absolute profit
        if profit_usd > 100000.0 {
            // Profit over $100k from a single arb is unrealistic
            return None;
        }

        // Estimate gas cost (simplified - should use actual gas estimation)
        let gas_cost_eth = self.config.trading.max_gas_price_gwei as f64
            * self.config.trading.gas_limit as f64
            / 1e9;

        // Assume 1 BNB ≈ $600 (BSC gas is in BNB)
        let estimated_gas_cost_usd = gas_cost_eth * 600.0;

        let net_profit_usd = profit_usd - estimated_gas_cost_usd;

        if net_profit_usd <= 0.0 {
            return None;
        }

        warn!(
            "💰 PROFITABLE ARBITRAGE FOUND! {} -> {} -> {} via {}/{}, profit: {} ({:.2}%)",
            amount_in, token1, token0, dex1_name, dex2_name, profit, profit_percent
        );

        Some(ArbitrageOpportunity::new(
            ArbStrategy::TwoLeg,
            vec![token0, token1, token0],
            vec![dex1_name.to_string(), dex2_name.to_string()],
            amount_in,
            profit,
            net_profit_usd,
            block_number,
        ))
    }

    /// Generate test amounts based on pool liquidity
    fn generate_test_amounts(&self, reserve: U256, decimals: u8) -> Vec<U256> {
        let base_unit = U256::from(10_u128.pow(decimals as u32));

        // Test amounts: 0.1%, 0.5%, 1%, 2%, 5% of reserve
        let percentages = vec![10, 50, 100, 200, 500]; // basis points

        percentages
            .iter()
            .filter_map(|&pct| {
                reserve
                    .checked_mul(U256::from(pct))?
                    .checked_div(U256::from(10000))
            })
            .filter(|&amt| amt >= base_unit) // Minimum 1 token
            .collect()
    }
}
