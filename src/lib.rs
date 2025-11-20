// Library exports for the MEV Arbitrage Bot
// This allows binary targets (in src/bin/) to access the modules

pub mod price_feed;
pub mod detector;
pub mod config;
pub mod utils;
pub mod watcher;
pub mod db;

// Re-export commonly used types for convenience
pub use price_feed::{PriceAggregator, DexPrice, TokenPriceInfo, PriceFeedError};
pub use detector::ApiDetector;
pub use config::Config;
pub use db::{OpportunityLogger, OpportunityRecord, OpportunityStatus};
