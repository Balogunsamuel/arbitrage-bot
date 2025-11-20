use anyhow::Result;
use ethers::types::{Address, U256};
use std::collections::HashMap;
use std::sync::Arc;
use tracing::{debug, info, warn};

use crate::config::Config;
use crate::price_feed::{DexScreenerClient, PriceAggregator};
use crate::price_feed::PriceOracle;
use crate::utils::types::{ArbStrategy, ArbitrageOpportunity};
use crate::utils::u256_to_f64;

/// API-based arbitrage detector
/// Fetches prices from DexScreener/1inch/OpenOcean for per-DEX arbitrage detection
pub struct ApiDetector {
    config: Arc<Config>,
    aggregator: Arc<PriceAggregator>,
    dexscreener: Arc<DexScreenerClient>,
    price_oracle: Arc<PriceOracle>,
}

/// Represents a profitable arbitrage opportunity with full cost breakdown
#[derive(Debug, Clone)]
pub struct ProfitBreakdown {
    pub token_pair: String,
    pub buy_dex: String,
    pub sell_dex: String,
    pub buy_price: f64,
    pub sell_price: f64,
    pub gross_profit_usd: f64,
    pub gross_profit_percent: f64,

    // Deductions
    pub swap_fee_buy: f64,       // Fee for buying on first DEX
    pub swap_fee_sell: f64,      // Fee for selling on second DEX
    pub slippage_cost: f64,      // Cost due to price slippage
    pub gas_cost_usd: f64,       // Estimated gas cost
    pub total_costs: f64,        // Sum of all fees

    // Net profit (after ALL deductions)
    pub net_profit_usd: f64,
    pub net_profit_percent: f64,
    pub is_profitable: bool,

    // Additional metadata
    pub trade_amount_usd: f64,
    pub price_impact_percent: f64,
}

impl ApiDetector {
    pub fn new(
        config: Arc<Config>,
        aggregator: Arc<PriceAggregator>,
        dexscreener: Arc<DexScreenerClient>,
        price_oracle: Arc<PriceOracle>,
    ) -> Self {
        Self {
            config,
            aggregator,
            dexscreener,
            price_oracle,
        }
    }

    /// Detect arbitrage opportunities using DexScreener for per-DEX prices
    pub async fn detect(&self) -> Result<Vec<ProfitBreakdown>> {
        let mut opportunities = Vec::new();

        info!("Fetching per-DEX prices from DexScreener (scanning ALL {} pairs)...", self.config.trading.token_pairs.len());

        let mut scanned_count = 0;
        let mut found_prices_count = 0;

        // Check each configured pair for arbitrage (NO FILTERING - scan everything!)
        for pair_config in &self.config.trading.token_pairs {
            scanned_count += 1;

            let token0: Address = pair_config.token0.address.parse()?;
            let token1: Address = pair_config.token1.address.parse()?;

            // Fetch per-DEX prices for the PAIR (not individual tokens)
            // This works better for WBNB pairs
            let (mut token0_price_info, mut token1_price_info) = match self.dexscreener.get_pair_prices(token0, token1).await {
                Ok((info0, info1)) => {
                    found_prices_count += 2; // Both tokens found
                    (info0, info1)
                },
                Err(e) => {
                    warn!("Failed to get pair prices for {}/{}: {}",
                        pair_config.token0.symbol, pair_config.token1.symbol, e);
                    continue;
                }
            };

            // Fill in token symbols
            token0_price_info.symbol = pair_config.token0.symbol.clone();
            token1_price_info.symbol = pair_config.token1.symbol.clone();

            info!(
                "📊 {}/{}: Checking {} DEXes for {} vs {} DEXes for {}",
                pair_config.token0.symbol,
                pair_config.token1.symbol,
                token0_price_info.dex_prices.len(),
                pair_config.token0.symbol,
                token1_price_info.dex_prices.len(),
                pair_config.token1.symbol
            );

            // Log actual prices for debugging
            for price_entry in &token0_price_info.dex_prices {
                debug!(
                    "  {} on {}: ${:.6} (liq: ${:.0})",
                    pair_config.token0.symbol,
                    price_entry.dex_name,
                    price_entry.price,
                    price_entry.liquidity_usd.unwrap_or(0.0)
                );
            }

            // Find cross-DEX arbitrage opportunities
            let cross_dex_opps = self
                .find_cross_dex_opportunities(
                    token0,
                    token1,
                    &token0_price_info,
                    &token1_price_info,
                    pair_config,
                )
                .await?;

            opportunities.extend(cross_dex_opps);
        }

        info!("\n📈 Scan Summary:");
        info!("  - Pairs attempted: {}", scanned_count);
        info!("  - Tokens with price data: {}", found_prices_count);
        info!("  - Profitable opportunities: {}", opportunities.len());

        if opportunities.is_empty() {
            info!("✓ No profitable opportunities found this cycle.");
        } else {
            info!("✅ Found {} profitable opportunities!", opportunities.len());
        }

        Ok(opportunities)
    }

    /// Find cross-DEX arbitrage opportunities for a token pair
    async fn find_cross_dex_opportunities(
        &self,
        token0: Address,
        token1: Address,
        token0_price_info: &crate::price_feed::TokenPriceInfo,
        token1_price_info: &crate::price_feed::TokenPriceInfo,
        pair_config: &crate::config::TokenPairConfig,
    ) -> Result<Vec<ProfitBreakdown>> {
        let mut opportunities = Vec::new();

        // Get DEX configurations
        let dex_fees: HashMap<String, u64> = self
            .config
            .trading
            .dexes
            .iter()
            .map(|dex| (dex.name.clone(), dex.fee_bps))
            .collect();

        // For each DEX price of token0, check against each DEX price of token1
        for buy_price_entry in &token0_price_info.dex_prices {
            for sell_price_entry in &token1_price_info.dex_prices {
                // Calculate implied exchange rate
                // If we buy token0 at buy_price (in USD) and sell for token1 at sell_price (in USD)

                let buy_dex = &buy_price_entry.dex_name;
                let sell_dex = &sell_price_entry.dex_name;

                // Skip if same DEX (no arbitrage possible)
                if buy_dex == sell_dex {
                    continue;
                }

                // Calculate profit breakdown
                if let Some(breakdown) = self
                    .calculate_profit_breakdown(
                        token0,
                        token1,
                        buy_price_entry.price,
                        sell_price_entry.price,
                        buy_dex,
                        sell_dex,
                        &dex_fees,
                        pair_config,
                    )
                    .await
                {
                    if breakdown.is_profitable {
                        opportunities.push(breakdown);
                    }
                }
            }
        }

        Ok(opportunities)
    }

    /// Calculate complete profit breakdown including all fees and costs
    async fn calculate_profit_breakdown(
        &self,
        _token0: Address,
        _token1: Address,
        buy_price_usd: f64,
        sell_price_usd: f64,
        buy_dex: &str,
        sell_dex: &str,
        dex_fees: &HashMap<String, u64>,
        pair_config: &crate::config::TokenPairConfig,
    ) -> Option<ProfitBreakdown> {
        // Trading amount in USD (configurable, starting with $1000 for example)
        let trade_amount_usd = 1000.0;

        // Calculate gross profit before fees
        let price_diff = sell_price_usd - buy_price_usd;
        let gross_profit_usd = (price_diff / buy_price_usd) * trade_amount_usd;
        let gross_profit_percent = (price_diff / buy_price_usd) * 100.0;

        // Get swap fees for each DEX (in basis points)
        let buy_fee_bps = dex_fees.get(buy_dex).copied().unwrap_or(30); // Default 0.3%
        let sell_fee_bps = dex_fees.get(sell_dex).copied().unwrap_or(30);

        // Calculate swap fees in USD
        let swap_fee_buy = trade_amount_usd * (buy_fee_bps as f64 / 10000.0);
        let swap_fee_sell = trade_amount_usd * (sell_fee_bps as f64 / 10000.0);

        // Calculate slippage cost (from config)
        let slippage_tolerance = self.config.trading.slippage_tolerance; // e.g., 0.01 = 1%
        let slippage_cost = trade_amount_usd * slippage_tolerance;

        // Estimate price impact (simplified - actual impact depends on liquidity)
        let price_impact_percent = (gross_profit_percent / 2.0).abs(); // Rough estimate

        // Estimate gas cost using real BNB price
        let gas_cost_usd = self.estimate_gas_cost_usd().await;

        // Total costs (including slippage)
        let total_costs = swap_fee_buy + swap_fee_sell + slippage_cost + gas_cost_usd;

        // Net profit (after ALL deductions)
        let net_profit_usd = gross_profit_usd - total_costs;
        let net_profit_percent = (net_profit_usd / trade_amount_usd) * 100.0;

        // Only return if net profit meets minimum threshold
        let is_profitable = net_profit_usd > self.config.trading.min_profit_usd
            && net_profit_percent > self.config.trading.min_profit_percent;

        Some(ProfitBreakdown {
            token_pair: format!("{}/{}", pair_config.token0.symbol, pair_config.token1.symbol),
            buy_dex: buy_dex.to_string(),
            sell_dex: sell_dex.to_string(),
            buy_price: buy_price_usd,
            sell_price: sell_price_usd,
            gross_profit_usd,
            gross_profit_percent,
            swap_fee_buy,
            swap_fee_sell,
            slippage_cost,
            gas_cost_usd,
            total_costs,
            net_profit_usd,
            net_profit_percent,
            is_profitable,
            trade_amount_usd,
            price_impact_percent,
        })
    }

    /// Estimate gas cost in USD using real BNB price
    async fn estimate_gas_cost_usd(&self) -> f64 {
        // Gas estimation:
        // - Typical arbitrage tx uses ~300,000 gas
        // - BSC gas price is usually 3-5 Gwei
        // - BNB price fetched from PriceOracle

        let gas_limit = self.config.trading.gas_limit;
        let gas_price_gwei = self.config.trading.max_gas_price_gwei;

        // Convert to BNB cost
        let gas_cost_bnb = (gas_limit as f64 * gas_price_gwei as f64) / 1e9;

        // Fetch real BNB price
        let bnb_price_usd = self
            .price_oracle
            .get_bnb_price_usd()
            .await
            .unwrap_or(600.0); // Fallback to $600 if fetch fails

        gas_cost_bnb * bnb_price_usd
    }
}
