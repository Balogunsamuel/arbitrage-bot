mod builder;
mod config;
mod db;
mod detector;
mod discovery;
mod executor;
mod flashbots;
mod metrics;
mod price_feed;
mod simulator;
mod utils;
mod watcher;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::sync::Arc;
use tracing::{error, info, warn, Level};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

use config::Config;
use db::Database;
use detector::ArbitrageDetector;
use executor::Executor;
use metrics::MetricsServer;
use watcher::MarketWatcher;

#[derive(Parser)]
#[command(name = "mev_arbitrage")]
#[command(about = "Production-ready MEV arbitrage bot", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Path to configuration file
    #[arg(short, long, default_value = "config.toml")]
    config: String,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the arbitrage bot
    Run {
        /// Simulation mode (no real transactions)
        #[arg(short, long)]
        simulate: bool,
    },
    /// Check configuration
    Check,
    /// Show statistics
    Stats,
    /// Test database connection
    TestDb,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Load environment variables from .env file
    dotenv::dotenv().ok();

    let cli = Cli::parse();

    // Load configuration
    let config = Config::from_file(&cli.config)?;
    config.validate()?;

    // Setup logging
    setup_logging(&config)?;

    info!("MEV Arbitrage Bot v{}", env!("CARGO_PKG_VERSION"));
    info!("Network: {} (Chain ID: {})", config.network.name, config.network.chain_id);

    match cli.command {
        Commands::Run { simulate } => run_bot(config, simulate).await,
        Commands::Check => check_config(config).await,
        Commands::Stats => show_stats(config).await,
        Commands::TestDb => test_database(config).await,
    }
}

/// Run the main arbitrage bot
async fn run_bot(config: Config, simulate: bool) -> Result<()> {
    let config = Arc::new(config);

    info!("Starting arbitrage bot...");

    if simulate {
        warn!("Running in SIMULATION mode - no real transactions will be sent");
    }

    // Initialize database
    let mut db = Database::new(&config.database.redis_url, config.database.enabled).await?;
    info!("Database initialized");

    // Start metrics server if enabled
    if config.monitoring.metrics_enabled {
        let metrics_server = MetricsServer::new(config.monitoring.metrics_port);
        tokio::spawn(async move {
            if let Err(e) = metrics_server.start().await {
                error!("Metrics server error: {}", e);
            }
        });
        info!("Metrics server started on port {}", config.monitoring.metrics_port);
    }

    // Initialize market watcher
    let mut market_watcher = MarketWatcher::new(config.clone()).await?;
    let pool_updates = market_watcher.subscribe();

    // Start watching pools
    market_watcher.start().await?;

    // Initialize arbitrage detector
    let detector = ArbitrageDetector::new(config.clone());
    let opportunities = detector.subscribe();

    // Start detector
    detector.start(pool_updates).await?;

    // Initialize executor
    let executor = Arc::new(Executor::new(config.clone()).await?);
    info!("Executor initialized");

    // Main event loop - listen for opportunities
    let mut opp_receiver = opportunities;

    info!("Bot is running. Waiting for arbitrage opportunities...");

    while let Ok(opportunity) = opp_receiver.recv().await {
        info!(
            "New opportunity detected: {} profit ({}%), Strategy: {:?}",
            opportunity.profit_usd, opportunity.profit_percent, opportunity.strategy
        );

        // Record opportunity
        metrics::record_opportunity_detected(opportunity.profit_usd);

        // Store in database
        if let Err(e) = db.store_opportunity(&opportunity).await {
            warn!("Failed to store opportunity: {}", e);
        }

        // Skip execution in simulation mode
        if simulate {
            info!("SIMULATION MODE - Skipping execution");
            continue;
        }

        // Execute opportunity
        let executor_clone = executor.clone();
        let mut db_clone = db.clone();

        tokio::spawn(async move {
            match executor_clone.execute(opportunity).await {
                Ok(result) => {
                    if result.success {
                        info!(
                            "Execution successful! Tx: {:?}, Profit: {}, Gas: {}",
                            result.transaction_hash, result.profit, result.gas_used
                        );
                        metrics::record_opportunity_executed(
                            result.profit.as_u128() as f64,
                            result.gas_used,
                        );
                    } else {
                        warn!("Execution failed: {:?}", result.transaction_hash);
                        metrics::record_opportunity_failed();
                    }

                    // Store execution result
                    if let Err(e) = db_clone.store_execution(&result).await {
                        warn!("Failed to store execution: {}", e);
                    }
                }
                Err(e) => {
                    error!("Execution error: {}", e);
                    metrics::record_opportunity_failed();
                }
            }
        });
    }

    Ok(())
}

/// Check configuration validity
async fn check_config(config: Config) -> Result<()> {
    info!("Configuration file is valid!");
    info!("Network: {}", config.network.name);
    info!("Chain ID: {}", config.network.chain_id);
    info!("RPC URL: {}", config.network.rpc_url);
    info!("Flashbots enabled: {}", config.flashbots.enabled);
    info!("Number of DEXes: {}", config.trading.dexes.len());
    info!("Number of token pairs: {}", config.trading.token_pairs.len());
    info!("Min profit USD: ${}", config.trading.min_profit_usd);
    info!("Min profit %: {}%", config.trading.min_profit_percent);

    Ok(())
}

/// Show statistics
async fn show_stats(config: Config) -> Result<()> {
    let mut db = Database::new(&config.database.redis_url, config.database.enabled).await?;

    let stats = db.get_stats().await?;

    info!("=== Arbitrage Bot Statistics ===");
    info!("Successful executions: {}", stats.successful_executions);
    info!("Failed executions: {}", stats.failed_executions);
    info!("Total profit: {}", stats.total_profit);

    let recent_opps = db.get_recent_opportunities(10).await?;
    info!("Recent opportunities: {}", recent_opps.len());

    for opp in recent_opps.iter().take(5) {
        info!(
            "  - {} profit: ${:.2} ({}%)",
            opp.id, opp.profit_usd, opp.profit_percent
        );
    }

    Ok(())
}

/// Test database connection
async fn test_database(config: Config) -> Result<()> {
    info!("Testing database connection...");

    let mut db = Database::new(&config.database.redis_url, config.database.enabled).await?;

    if db.health_check().await? {
        info!("Database connection successful!");
    } else {
        error!("Database connection failed!");
    }

    Ok(())
}

/// Setup logging configuration
fn setup_logging(config: &Config) -> Result<()> {
    let log_level = match config.monitoring.log_level.as_str() {
        "trace" => Level::TRACE,
        "debug" => Level::DEBUG,
        "info" => Level::INFO,
        "warn" => Level::WARN,
        "error" => Level::ERROR,
        _ => Level::INFO,
    };

    let filter = EnvFilter::from_default_env()
        .add_directive(log_level.into())
        // Suppress DEBUG logs from pool_stream to reduce noise
        .add_directive("mev_arbitrage::watcher::pool_stream=info".parse()?)
        // Suppress DEBUG logs from other watcher components
        .add_directive("mev_arbitrage::watcher=info".parse()?);

    if let Some(log_file) = &config.monitoring.log_file {
        // Log to both file and stdout
        let file_appender = tracing_appender::rolling::daily("logs", log_file);

        tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer().with_writer(std::io::stdout))
            .with(fmt::layer().with_writer(file_appender).with_ansi(false))
            .init();
    } else {
        // Log to stdout only
        tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer())
            .init();
    }

    Ok(())
}

impl Clone for Database {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
            enabled: self.enabled,
        }
    }
}
