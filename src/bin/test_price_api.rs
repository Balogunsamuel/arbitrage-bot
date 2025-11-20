/// Test utility for price feed API
/// Usage: cargo run --bin test_price_api

use anyhow::Result;
use ethers::types::{Address, U256};
use mev_arbitrage::PriceAggregator;
use std::str::FromStr;
use tracing::{info, Level};
use tracing_subscriber::FmtSubscriber;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .finish();
    tracing::subscriber::set_global_default(subscriber)?;

    // Load .env
    dotenv::dotenv().ok();

    // Get API keys from environment
    let mut oneinch_keys = Vec::new();
    if let Ok(key1) = std::env::var("ONEINCH_API_KEY_1") {
        oneinch_keys.push(key1);
    }
    if let Ok(key2) = std::env::var("ONEINCH_API_KEY_2") {
        oneinch_keys.push(key2);
    }
    if let Ok(key3) = std::env::var("ONEINCH_API_KEY_3") {
        oneinch_keys.push(key3);
    }

    if oneinch_keys.is_empty() {
        anyhow::bail!("No 1inch API keys found. Set ONEINCH_API_KEY_1, _2, _3 in .env");
    }

    let openocean_key = std::env::var("OPENOCEAN_API_KEY")
        .expect("OPENOCEAN_API_KEY not set");
    let openocean_url = std::env::var("OPENOCEAN_API_URL")
        .unwrap_or_else(|_| "https://open-api-pro.openocean.finance".to_string());

    info!("Initializing Price Aggregator...");
    info!("  - 1inch API keys: {}", oneinch_keys.len());
    info!("  - OpenOcean API: {}", openocean_url);

    // Create price aggregator
    let aggregator = PriceAggregator::new(
        oneinch_keys,
        openocean_key,
        openocean_url,
        30, // 30 second cache TTL
    );

    // BSC token addresses
    let wbnb = Address::from_str("0xbb4CdB9CBd36B01bD1cBaEBF2De08d9173bc095c")?;
    let usdt = Address::from_str("0x55d398326f99059fF775485246999027B3197955")?;
    let busd = Address::from_str("0xe9e7CEA3DedcA5984780Bafc599bD69ADd087D56")?;
    let cake = Address::from_str("0x0E09FaBB73Bd3Ade0a17ECC321fD13a19e81cE82")?;

    // Test 1: Get WBNB/USDT price
    info!("\n========================================");
    info!("Test 1: Fetching WBNB/USDT price");
    info!("========================================");

    let amount = U256::from(10).pow(U256::from(18)); // 1 WBNB
    match aggregator.get_token_price(wbnb, usdt, amount).await {
        Ok(price_info) => {
            info!("\nToken: {} ({:?})", price_info.symbol, price_info.token_address);
            info!("Average Price: ${:.4}", price_info.average_price);
            info!("Max Price: ${:.4}", price_info.max_price);
            info!("Min Price: ${:.4}", price_info.min_price);
            info!("Price Spread: {:.2}%", price_info.price_spread_percent);

            info!("\nPrices by DEX:");
            for dex_price in &price_info.dex_prices {
                info!("  - {}: ${:.4}", dex_price.dex_name, dex_price.price);
            }

            // Check for arbitrage opportunity
            if price_info.has_arbitrage_opportunity(0.5) {
                info!("\n🚨 ARBITRAGE OPPORTUNITY DETECTED!");
                if let Some((buy_dex, sell_dex, profit_usd, profit_percent)) =
                    aggregator.calculate_arbitrage_profit(&price_info, amount)
                {
                    info!("  Buy on:  {}", buy_dex);
                    info!("  Sell on: {}", sell_dex);
                    info!("  Profit:  ${:.2} ({:.2}%)", profit_usd, profit_percent);
                }
            }
        }
        Err(e) => {
            info!("❌ Error fetching WBNB/USDT price: {}", e);
        }
    }

    // Test 2: Get multiple token prices
    info!("\n========================================");
    info!("Test 2: Fetching multiple token prices");
    info!("========================================");

    let token_pairs = vec![
        (wbnb, usdt), // WBNB/USDT
        (wbnb, busd), // WBNB/BUSD
        (cake, usdt), // CAKE/USDT
    ];

    match aggregator.get_prices_for_tokens(token_pairs, amount).await {
        Ok(prices) => {
            info!("\nFetched {} token prices:", prices.len());
            for (token_addr, price_info) in prices.iter() {
                info!("\n{} ({:?}):", price_info.symbol, token_addr);
                info!("  Average: ${:.4}", price_info.average_price);
                info!("  Spread:  {:.2}%", price_info.price_spread_percent);

                if price_info.price_spread_percent > 0.5 {
                    info!("  ⚠️  Potential arbitrage ({:.2}% spread)", price_info.price_spread_percent);
                }
            }
        }
        Err(e) => {
            info!("❌ Error fetching multiple prices: {}", e);
        }
    }

    // Test 3: Cache statistics
    info!("\n========================================");
    info!("Test 3: Cache Statistics");
    info!("========================================");

    let (total, valid) = aggregator.get_cache_stats().await;
    info!("Cache entries: {} total, {} valid", total, valid);

    info!("\n✅ API price feed test completed!");
    info!("\nNext steps:");
    info!("  1. Integrate this into your arbitrage detector");
    info!("  2. Replace pool reserve monitoring with API calls");
    info!("  3. Calculate arbitrage opportunities using these prices");

    Ok(())
}
