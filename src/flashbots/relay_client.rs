use anyhow::Result;
use ethers::prelude::*;
use ethers::utils::keccak256;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tracing::{debug, info, warn};

use crate::config::Config;
use crate::utils::types::Bundle;

/// Flashbots relay client for bundle submission
pub struct FlashbotsRelayClient {
    relay_url: String,
    auth_signer: LocalWallet,
    client: reqwest::Client,
    #[allow(dead_code)]
    chain_id: u64,
}

#[derive(Debug, Serialize)]
struct FlashbotsRequest {
    jsonrpc: String,
    id: u64,
    method: String,
    params: Vec<serde_json::Value>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct FlashbotsResponse {
    jsonrpc: String,
    id: u64,
    result: Option<serde_json::Value>,
    error: Option<FlashbotsError>,
}

#[derive(Debug, Deserialize)]
struct FlashbotsError {
    code: i64,
    message: String,
}

#[derive(Debug, Serialize)]
struct BundleParams {
    #[serde(rename = "txs")]
    transactions: Vec<String>,
    #[serde(rename = "blockNumber")]
    block_number: String,
    #[serde(rename = "minTimestamp", skip_serializing_if = "Option::is_none")]
    min_timestamp: Option<u64>,
    #[serde(rename = "maxTimestamp", skip_serializing_if = "Option::is_none")]
    max_timestamp: Option<u64>,
}

impl FlashbotsRelayClient {
    /// Create a new Flashbots relay client
    pub fn new(config: &Config) -> Result<Self> {
        let auth_key = &config.flashbots.auth_key;
        let auth_signer = auth_key.parse::<LocalWallet>()?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;

        Ok(Self {
            relay_url: config.flashbots.relay_url.clone(),
            auth_signer,
            client,
            chain_id: config.network.chain_id,
        })
    }

    /// Send a bundle to Flashbots relay
    pub async fn send_bundle(&self, bundle: &Bundle) -> Result<String> {
        info!("Sending bundle to Flashbots relay for block {}", bundle.block_number);

        let params = BundleParams {
            transactions: bundle.transactions.clone(),
            block_number: format!("0x{:x}", bundle.block_number),
            min_timestamp: bundle.min_timestamp,
            max_timestamp: bundle.max_timestamp,
        };

        let request = FlashbotsRequest {
            jsonrpc: "2.0".to_string(),
            id: 1,
            method: "eth_sendBundle".to_string(),
            params: vec![serde_json::to_value(params)?],
        };

        let body = serde_json::to_string(&request)?;
        let signature = self.sign_request(&body).await?;

        let response = self
            .client
            .post(&self.relay_url)
            .header("Content-Type", "application/json")
            .header("X-Flashbots-Signature", signature)
            .body(body)
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            anyhow::bail!("Flashbots relay error: {}", error_text);
        }

        let fb_response: FlashbotsResponse = response.json().await?;

        if let Some(error) = fb_response.error {
            anyhow::bail!("Flashbots error {}: {}", error.code, error.message);
        }

        let result = fb_response
            .result
            .ok_or_else(|| anyhow::anyhow!("No result in response"))?;

        let bundle_hash = result
            .get("bundleHash")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        info!("Bundle submitted successfully: {}", bundle_hash);

        Ok(bundle_hash)
    }

    /// Simulate a bundle before sending
    pub async fn simulate_bundle(&self, bundle: &Bundle) -> Result<serde_json::Value> {
        debug!("Simulating bundle for block {}", bundle.block_number);

        let params = BundleParams {
            transactions: bundle.transactions.clone(),
            block_number: format!("0x{:x}", bundle.block_number),
            min_timestamp: bundle.min_timestamp,
            max_timestamp: bundle.max_timestamp,
        };

        let request = FlashbotsRequest {
            jsonrpc: "2.0".to_string(),
            id: 1,
            method: "eth_callBundle".to_string(),
            params: vec![
                serde_json::to_value(params)?,
                serde_json::to_value(format!("0x{:x}", bundle.block_number))?,
            ],
        };

        let body = serde_json::to_string(&request)?;
        let signature = self.sign_request(&body).await?;

        let response = self
            .client
            .post(&self.relay_url)
            .header("Content-Type", "application/json")
            .header("X-Flashbots-Signature", signature)
            .body(body)
            .send()
            .await?;

        let fb_response: FlashbotsResponse = response.json().await?;

        if let Some(error) = fb_response.error {
            anyhow::bail!("Simulation error {}: {}", error.code, error.message);
        }

        fb_response
            .result
            .ok_or_else(|| anyhow::anyhow!("No simulation result"))
    }

    /// Get bundle stats (if supported by relay)
    #[allow(dead_code)]
    pub async fn get_bundle_stats(&self, bundle_hash: &str, block_number: u64) -> Result<serde_json::Value> {
        let request = FlashbotsRequest {
            jsonrpc: "2.0".to_string(),
            id: 1,
            method: "flashbots_getBundleStats".to_string(),
            params: vec![
                serde_json::to_value(bundle_hash)?,
                serde_json::to_value(format!("0x{:x}", block_number))?,
            ],
        };

        let body = serde_json::to_string(&request)?;
        let signature = self.sign_request(&body).await?;

        let response = self
            .client
            .post(&self.relay_url)
            .header("Content-Type", "application/json")
            .header("X-Flashbots-Signature", signature)
            .body(body)
            .send()
            .await?;

        let fb_response: FlashbotsResponse = response.json().await?;

        fb_response
            .result
            .ok_or_else(|| anyhow::anyhow!("No bundle stats available"))
    }

    /// Sign a Flashbots request
    async fn sign_request(&self, body: &str) -> Result<String> {
        let body_hash = keccak256(body.as_bytes());
        let signature = self.auth_signer.sign_hash(H256::from(body_hash))?;

        let signature_str = format!(
            "0x{:x}:0x{}",
            self.auth_signer.address(),
            hex::encode(signature.to_vec())
        );

        Ok(signature_str)
    }

    /// Send bundle to multiple blocks (for higher inclusion probability)
    #[allow(dead_code)]
    pub async fn send_bundle_multi_block(
        &self,
        bundle: &Bundle,
        num_blocks: u64,
    ) -> Result<Vec<String>> {
        let mut bundle_hashes = Vec::new();

        for i in 0..num_blocks {
            let mut block_bundle = bundle.clone();
            block_bundle.block_number += i;

            match self.send_bundle(&block_bundle).await {
                Ok(hash) => {
                    info!("Bundle sent for block {}: {}", block_bundle.block_number, hash);
                    bundle_hashes.push(hash);
                }
                Err(e) => {
                    warn!("Failed to send bundle for block {}: {}", block_bundle.block_number, e);
                }
            }

            // Small delay between submissions
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        Ok(bundle_hashes)
    }
}
