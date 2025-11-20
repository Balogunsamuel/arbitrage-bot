use anyhow::{Context, Result};
use ethers::types::{Address, Bytes, U256};
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::utils::types::SimulationResult;

/// Client for Tenderly simulation API
pub struct TenderlyClient {
    api_key: String,
    project: String,
    username: String,
    client: reqwest::Client,
}

#[derive(Debug, Serialize)]
struct TenderlySimulationRequest {
    network_id: String,
    from: String,
    to: String,
    input: String,
    value: String,
    gas: u64,
    gas_price: String,
    save: bool,
    save_if_fails: bool,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct TenderlySimulationResponse {
    transaction: TenderlyTransaction,
    #[allow(dead_code)]
    simulation: TenderlySimulation,
}

#[derive(Debug, Deserialize)]
struct TenderlyTransaction {
    gas_used: u64,
    status: bool,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct TenderlySimulation {
    #[allow(dead_code)]
    status: bool,
}

impl TenderlyClient {
    pub fn new(api_key: String, username: String, project: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to build HTTP client");

        Self {
            api_key,
            project,
            username,
            client,
        }
    }

    /// Simulate a transaction using Tenderly
    pub async fn simulate_transaction(
        &self,
        from: Address,
        to: Address,
        data: Bytes,
        value: U256,
    ) -> Result<SimulationResult> {
        let url = format!(
            "https://api.tenderly.co/api/v1/account/{}/project/{}/simulate",
            self.username, self.project
        );

        let request = TenderlySimulationRequest {
            network_id: "56".to_string(), // BSC mainnet
            from: format!("{:?}", from),
            to: format!("{:?}", to),
            input: format!("0x{}", hex::encode(&data)),
            value: format!("{}", value),
            gas: 8000000,
            gas_price: "5000000000".to_string(), // 5 Gwei
            save: false,
            save_if_fails: false,
        };

        let response = self
            .client
            .post(&url)
            .header("X-Access-Key", &self.api_key)
            .json(&request)
            .send()
            .await
            .context("Failed to send simulation request")?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            anyhow::bail!("Tenderly simulation failed: {}", error_text);
        }

        let sim_response: TenderlySimulationResponse = response
            .json()
            .await
            .context("Failed to parse simulation response")?;

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        if sim_response.transaction.status {
            Ok(SimulationResult {
                success: true,
                profit: U256::zero(), // Would need to parse logs for actual profit
                gas_used: sim_response.transaction.gas_used,
                error_message: None,
                timestamp,
            })
        } else {
            Ok(SimulationResult {
                success: false,
                profit: U256::zero(),
                gas_used: sim_response.transaction.gas_used,
                error_message: Some("Transaction reverted".to_string()),
                timestamp,
            })
        }
    }

    /// Simulate on a fork at a specific block
    pub async fn simulate_on_fork(
        &self,
        from: Address,
        to: Address,
        data: Bytes,
        value: U256,
        _block_number: u64,
    ) -> Result<SimulationResult> {
        // Similar to simulate_transaction but with block_number parameter
        // TODO: Implementation should include block_number in the request
        self.simulate_transaction(from, to, data, value).await
    }
}
