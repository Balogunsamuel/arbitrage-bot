pub mod two_leg;
pub mod api_detector;

use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, info};

use crate::config::Config;
use crate::utils::types::{ArbitrageOpportunity, PoolPair, PoolReserves};
use crate::watcher::PoolUpdateEvent;

pub use two_leg::TwoLegDetector;
pub use api_detector::ApiDetector;

/// Main arbitrage detector that coordinates different strategies
pub struct ArbitrageDetector {
    #[allow(dead_code)]
    config: Arc<Config>,
    pool_states: Arc<RwLock<HashMap<PoolPair, PoolReserves>>>,
    two_leg_detector: TwoLegDetector,
    opportunity_sender: broadcast::Sender<ArbitrageOpportunity>,
}

impl ArbitrageDetector {
    pub fn new(config: Arc<Config>) -> Self {
        let pool_states = Arc::new(RwLock::new(HashMap::new()));
        let (opportunity_sender, _) = broadcast::channel(100);

        let two_leg_detector = TwoLegDetector::new(
            config.clone(),
            pool_states.clone(),
        );

        Self {
            config,
            pool_states,
            two_leg_detector,
            opportunity_sender,
        }
    }

    /// Subscribe to arbitrage opportunities
    pub fn subscribe(&self) -> broadcast::Receiver<ArbitrageOpportunity> {
        self.opportunity_sender.subscribe()
    }

    /// Start listening for pool updates and detecting opportunities
    pub async fn start(&self, mut pool_updates: broadcast::Receiver<PoolUpdateEvent>) -> Result<()> {
        info!("Starting arbitrage detector...");

        let pool_states = self.pool_states.clone();
        let two_leg_detector = self.two_leg_detector.clone();
        let opportunity_sender = self.opportunity_sender.clone();

        tokio::spawn(async move {
            while let Ok(update) = pool_updates.recv().await {
                // Update pool state
                {
                    let mut states = pool_states.write().await;
                    states.insert(update.pool.clone(), update.reserves.clone());
                }

                debug!(
                    "Pool updated: {:?} on {} - reserves: {} / {}",
                    update.pool.pool_address,
                    update.pool.dex_name,
                    update.reserves.reserve0,
                    update.reserves.reserve1
                );

                // Detect two-leg arbitrage opportunities
                if let Ok(opportunities) = two_leg_detector.detect().await {
                    for opp in opportunities {
                        info!(
                            "Opportunity detected! Strategy: {:?}, Profit: {} ({:.2}%), Amount: {}",
                            opp.strategy, opp.expected_profit, opp.profit_percent, opp.amount_in
                        );

                        let _ = opportunity_sender.send(opp);
                    }
                }
            }

            info!("Arbitrage detector stopped");
        });

        Ok(())
    }
}
