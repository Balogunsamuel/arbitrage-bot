use lazy_static::lazy_static;
use prometheus::{
    register_counter, register_gauge, register_histogram, Counter, Encoder, Gauge, Histogram,
    TextEncoder,
};
use std::net::SocketAddr;
use tracing::info;
use warp::Filter;

lazy_static! {
    // Opportunity metrics
    pub static ref OPPORTUNITIES_DETECTED: Counter = register_counter!(
        "arb_opportunities_detected_total",
        "Total number of arbitrage opportunities detected"
    )
    .unwrap();

    pub static ref OPPORTUNITIES_EXECUTED: Counter = register_counter!(
        "arb_opportunities_executed_total",
        "Total number of arbitrage opportunities executed"
    )
    .unwrap();

    pub static ref OPPORTUNITIES_FAILED: Counter = register_counter!(
        "arb_opportunities_failed_total",
        "Total number of failed arbitrage executions"
    )
    .unwrap();

    // Profit metrics
    pub static ref TOTAL_PROFIT_USD: Gauge = register_gauge!(
        "arb_total_profit_usd",
        "Total profit in USD from successful arbitrages"
    )
    .unwrap();

    pub static ref PROFIT_PER_TRADE: Histogram = register_histogram!(
        "arb_profit_per_trade_usd",
        "Profit per trade in USD"
    )
    .unwrap();

    // Gas metrics
    pub static ref GAS_USED: Histogram = register_histogram!(
        "arb_gas_used",
        "Gas used per arbitrage transaction"
    )
    .unwrap();

    pub static ref GAS_PRICE_GWEI: Gauge = register_gauge!(
        "arb_gas_price_gwei",
        "Current gas price in Gwei"
    )
    .unwrap();

    // Pool metrics
    pub static ref POOLS_WATCHED: Gauge = register_gauge!(
        "arb_pools_watched",
        "Number of pools being watched"
    )
    .unwrap();

    pub static ref POOL_UPDATES: Counter = register_counter!(
        "arb_pool_updates_total",
        "Total number of pool updates received"
    )
    .unwrap();

    // Execution metrics
    pub static ref FLASHBOTS_BUNDLES_SENT: Counter = register_counter!(
        "arb_flashbots_bundles_sent_total",
        "Total number of Flashbots bundles sent"
    )
    .unwrap();

    pub static ref FLASHBOTS_BUNDLES_INCLUDED: Counter = register_counter!(
        "arb_flashbots_bundles_included_total",
        "Total number of Flashbots bundles included in blocks"
    )
    .unwrap();

    pub static ref SIMULATION_SUCCESS: Counter = register_counter!(
        "arb_simulation_success_total",
        "Total number of successful simulations"
    )
    .unwrap();

    pub static ref SIMULATION_FAILED: Counter = register_counter!(
        "arb_simulation_failed_total",
        "Total number of failed simulations"
    )
    .unwrap();

    // System metrics
    pub static ref CURRENT_BLOCK: Gauge = register_gauge!(
        "arb_current_block",
        "Current block number"
    )
    .unwrap();
}

/// Metrics server for Prometheus
pub struct MetricsServer {
    port: u16,
}

impl MetricsServer {
    pub fn new(port: u16) -> Self {
        Self { port }
    }

    /// Start the metrics HTTP server
    pub async fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        let addr: SocketAddr = ([0, 0, 0, 0], self.port).into();

        info!("Starting metrics server on {}", addr);

        let metrics_route = warp::path("metrics").map(|| {
            let encoder = TextEncoder::new();
            let metric_families = prometheus::gather();
            let mut buffer = Vec::new();

            encoder.encode(&metric_families, &mut buffer).unwrap();

            warp::reply::with_header(buffer, "Content-Type", encoder.format_type())
        });

        let health_route = warp::path("health").map(|| warp::reply::json(&serde_json::json!({
            "status": "healthy"
        })));

        let routes = metrics_route.or(health_route);

        warp::serve(routes).run(addr).await;

        Ok(())
    }
}

/// Record an opportunity detection
pub fn record_opportunity_detected(profit_usd: f64) {
    OPPORTUNITIES_DETECTED.inc();
    PROFIT_PER_TRADE.observe(profit_usd);
}

/// Record an opportunity execution
pub fn record_opportunity_executed(profit_usd: f64, gas_used: u64) {
    OPPORTUNITIES_EXECUTED.inc();
    TOTAL_PROFIT_USD.add(profit_usd);
    GAS_USED.observe(gas_used as f64);
}

/// Record a failed execution
pub fn record_opportunity_failed() {
    OPPORTUNITIES_FAILED.inc();
}

/// Record a pool update
#[allow(dead_code)]
pub fn record_pool_update() {
    POOL_UPDATES.inc();
}

/// Record a Flashbots bundle submission
#[allow(dead_code)]
pub fn record_flashbots_bundle_sent() {
    FLASHBOTS_BUNDLES_SENT.inc();
}

/// Record a successful simulation
#[allow(dead_code)]
pub fn record_simulation_success() {
    SIMULATION_SUCCESS.inc();
}

/// Record a failed simulation
#[allow(dead_code)]
pub fn record_simulation_failed() {
    SIMULATION_FAILED.inc();
}

/// Update current block number
#[allow(dead_code)]
pub fn update_current_block(block_number: u64) {
    CURRENT_BLOCK.set(block_number as f64);
}

/// Update number of pools being watched
#[allow(dead_code)]
pub fn update_pools_watched(count: usize) {
    POOLS_WATCHED.set(count as f64);
}

/// Update gas price
#[allow(dead_code)]
pub fn update_gas_price(gwei: f64) {
    GAS_PRICE_GWEI.set(gwei);
}
