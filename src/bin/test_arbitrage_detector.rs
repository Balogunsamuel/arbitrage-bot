/// Test utility for API-based arbitrage detection
/// Usage: cargo run --bin test_arbitrage_detector -- -c config.mainnet.toml

use anyhow::Result;
use mev_arbitrage::{ApiDetector, Config, PriceAggregator};
use mev_arbitrage::price_feed::{DexScreenerClient, PriceOracle};
use std::sync::Arc;
use tracing::{info, Level};
use tracing_subscriber::FmtSubscriber;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .finish();
    tracing::subscriber::set_global_default(subscriber)?;

    info!("🚀 Starting API-Based Arbitrage Detector Test\n");

    // Load configuration
    let config = Config::from_file("config.mainnet.toml")?;
    config.validate()?;

    info!("Configuration loaded:");
    info!("  - Network: {}", config.network.name);
    info!("  - DEXes: {}", config.trading.dexes.len());
    info!("  - Token pairs: {}", config.trading.token_pairs.len());
    info!("  - Min profit: ${:.2} or {:.2}%",
        config.trading.min_profit_usd,
        config.trading.min_profit_percent
    );

    // Check if price feed is enabled
    let price_feed_config = match &config.price_feed {
        Some(pf) if pf.enabled => pf,
        _ => {
            anyhow::bail!("Price feed not enabled in config! Set price_feed.enabled = true in config.mainnet.toml");
        }
    };

    info!("\nPrice Feed Configuration:");
    info!("  - 1inch API keys: {}", price_feed_config.oneinch_api_keys.len());
    info!("  - OpenOcean API: {}", price_feed_config.openocean_api_url);
    info!("  - Cache TTL: {}s", price_feed_config.cache_ttl_seconds);
    info!("  - Fetch interval: {}s", price_feed_config.fetch_interval_seconds);

    // Initialize price aggregator
    info!("\n📊 Initializing Price Aggregator...");
    let aggregator = Arc::new(PriceAggregator::new(
        price_feed_config.oneinch_api_keys.clone(),
        price_feed_config.openocean_api_key.clone(),
        price_feed_config.openocean_api_url.clone(),
        price_feed_config.cache_ttl_seconds,
    ));

    // Initialize DexScreener client
    info!("📊 Initializing DexScreener Client...");
    let dexscreener = Arc::new(DexScreenerClient::new());

    // Initialize Price Oracle
    info!("💰 Initializing Price Oracle...");
    let price_oracle = Arc::new(PriceOracle::new(
        price_feed_config.oneinch_api_keys.clone(),
        price_feed_config.cache_ttl_seconds,
    ));

    // Initialize API detector
    info!("🔍 Initializing API-Based Arbitrage Detector...\n");
    let detector = ApiDetector::new(
        Arc::new(config),
        aggregator,
        dexscreener,
        price_oracle,
    );

    // Run detection loop
    info!("========================================");
    info!("  SCANNING FOR ARBITRAGE OPPORTUNITIES");
    info!("========================================\n");

    let mut cycle = 1;
    loop {
        info!("--- Scan Cycle #{} ({}) ---", cycle, chrono::Local::now().format("%H:%M:%S"));

        match detector.detect().await {
            Ok(opportunities) => {
                if opportunities.is_empty() {
                    info!("✓ No profitable opportunities found this cycle.\n");
                } else {
                    info!("\n✅ Found {} profitable opportunities!", opportunities.len());

                    for (i, breakdown) in opportunities.iter().enumerate() {
                        info!("\n╔════ Opportunity #{} ════╗", i + 1);
                        info!("║ Token Pair: {}", breakdown.token_pair);
                        info!("║ Buy DEX: {} @ ${:.6}", breakdown.buy_dex, breakdown.buy_price);
                        info!("║ Sell DEX: {} @ ${:.6}", breakdown.sell_dex, breakdown.sell_price);
                        info!("║");
                        info!("║ Trade Size: ${:.2}", breakdown.trade_amount_usd);
                        info!("║ Gross Profit: ${:.2} ({:.2}%)",
                            breakdown.gross_profit_usd,
                            breakdown.gross_profit_percent
                        );
                        info!("║");
                        info!("║ 📊 Cost Breakdown:");
                        info!("║   - Swap Fee (Buy): ${:.2}", breakdown.swap_fee_buy);
                        info!("║   - Swap Fee (Sell): ${:.2}", breakdown.swap_fee_sell);
                        info!("║   - Slippage Cost: ${:.2}", breakdown.slippage_cost);
                        info!("║   - Gas Cost: ${:.2}", breakdown.gas_cost_usd);
                        info!("║   - Price Impact: {:.2}%", breakdown.price_impact_percent);
                        info!("║   - Total Costs: ${:.2}", breakdown.total_costs);
                        info!("║");
                        info!("║ 💰 Net Profit: ${:.2} ({:.2}%)",
                            breakdown.net_profit_usd,
                            breakdown.net_profit_percent
                        );
                        info!("║ Status: {}",
                            if breakdown.is_profitable { "✅ PROFITABLE" } else { "❌ NOT PROFITABLE" }
                        );
                        info!("╚═══════════════════════╝");
                    }

                    info!("\n⚠️  Note: These opportunities use DexScreener per-DEX prices.");
                    info!("    Real execution requires validation and proper safety checks.\n");
                }
            }
            Err(e) => {
                info!("❌ Error during detection: {}\n", e);
            }
        }

        // Wait before next scan
        info!("Waiting 5 seconds before next scan...\n");
        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

        cycle += 1;
    }

    Ok(())
}
