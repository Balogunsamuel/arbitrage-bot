use anyhow::{Context, Result};
use ethers::prelude::*;
use std::sync::Arc;
use std::fs;

abigen!(
    ArbitrageExecutor,
    "./out/ArbitrageExecutor.sol/ArbitrageExecutor.json"
);

#[tokio::main]
async fn main() -> Result<()> {
    dotenv::dotenv().ok();

    println!("=== ArbitrageExecutor Deployment (Rust) ===\n");

    // Load configuration
    let private_key = std::env::var("PRIVATE_KEY")
        .context("PRIVATE_KEY not set in .env")?;

    let rpc_url = std::env::var("BSC_TESTNET_RPC_URL")
        .context("BSC_TESTNET_RPC_URL not set in .env")?;

    // Setup provider and wallet
    let provider = Provider::<Http>::try_from(&rpc_url)
        .context("Failed to create provider")?;

    let chain_id = provider.get_chainid().await?.as_u64();
    println!("Connected to chain ID: {}", chain_id);

    let wallet = private_key.parse::<LocalWallet>()
        .context("Failed to parse private key")?
        .with_chain_id(chain_id);

    let deployer_address = wallet.address();
    println!("Deployer address: {:?}", deployer_address);

    // Get balance
    let balance = provider.get_balance(deployer_address, None).await?;
    println!("Deployer balance: {} BNB\n", ethers::utils::format_ether(balance));

    // Get profit recipient
    let profit_recipient = std::env::var("PROFIT_RECIPIENT")
        .unwrap_or_else(|_| format!("{:?}", deployer_address));

    let profit_recipient_addr: Address = profit_recipient.parse()
        .context("Invalid profit recipient address")?;

    println!("Profit recipient: {:?}", profit_recipient_addr);
    println!("\nProceeding with deployment...\n");

    // Create client
    let client = Arc::new(SignerMiddleware::new(provider.clone(), wallet));

    // Deploy contract
    let deployer = ArbitrageExecutor::deploy(client.clone(), profit_recipient_addr)
        .context("Failed to create deployment transaction")?;

    println!("Sending deployment transaction...");

    let (contract, receipt) = deployer.send_with_receipt().await
        .context("Failed to send deployment transaction")?;

    let address = contract.address();

    println!("\nDeployment successful!");
    println!("Transaction hash: {:?}", receipt.transaction_hash);
    println!("Gas used: {}", receipt.gas_used.unwrap_or_default());
    println!("Contract address: {:?}", address);

    // Save deployment info
    let deployment_info = serde_json::json!({
        "network": "bsc_testnet",
        "chainId": chain_id,
        "contractAddress": format!("{:?}", address),
        "profitRecipient": format!("{:?}", profit_recipient_addr),
        "deployedAt": chrono::Utc::now().to_rfc3339(),
        "deployer": format!("{:?}", deployer_address),
        "transactionHash": format!("{:?}", receipt.transaction_hash),
        "gasUsed": receipt.gas_used.unwrap_or_default().as_u64()
    });

    fs::create_dir_all("deployments")?;
    let filename = format!("deployments/bsc_testnet_{}.json", chrono::Utc::now().timestamp());
    fs::write(&filename, serde_json::to_string_pretty(&deployment_info)?)?;

    println!("\nDeployment info saved to: {}", filename);
    println!("\nNext steps:");
    println!("1. Update config.toml with contract address: {:?}", address);
    println!("2. Run: ./scripts/setup_contract.sh");
    println!("3. Fund the contract with initial capital");
    println!("4. Run the bot: cargo run -- run");

    Ok(())
}
