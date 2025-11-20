const hre = require("hardhat");
const fs = require('fs');
const path = require('path');

async function main() {
  console.log("=== ArbitrageExecutor Deployment (Hardhat) ===\n");

  const [deployer] = await hre.ethers.getSigners();
  console.log("Deploying with account:", deployer.address);

  const balance = await hre.ethers.provider.getBalance(deployer.address);
  console.log("Account balance:", hre.ethers.formatEther(balance), "BNB\n");

  // Get profit recipient from environment or use deployer address
  const profitRecipient = process.env.PROFIT_RECIPIENT || deployer.address;
  console.log("Profit recipient:", profitRecipient);

  // Deploy contract
  console.log("\nDeploying ArbitrageExecutor...");
  const ArbitrageExecutor = await hre.ethers.getContractFactory("ArbitrageExecutor");
  const arbitrage = await ArbitrageExecutor.deploy(profitRecipient);

  console.log("Waiting for deployment...");
  await arbitrage.waitForDeployment();

  const address = await arbitrage.getAddress();
  const deployTx = arbitrage.deploymentTransaction();

  console.log("\n=== Deployment Successful ===");
  console.log("Contract address:", address);
  console.log("Transaction hash:", deployTx.hash);
  console.log("Gas used:", deployTx.gasLimit.toString());

  // Save deployment info
  const deploymentInfo = {
    network: hre.network.name,
    chainId: hre.network.config.chainId,
    contractAddress: address,
    profitRecipient: profitRecipient,
    deployedAt: new Date().toISOString(),
    deployer: deployer.address,
    transactionHash: deployTx.hash,
    gasLimit: deployTx.gasLimit.toString()
  };

  const deploymentsDir = path.join(__dirname, '..', 'deployments');
  if (!fs.existsSync(deploymentsDir)) {
    fs.mkdirSync(deploymentsDir, { recursive: true });
  }

  const filename = path.join(deploymentsDir, `${hre.network.name}_${Date.now()}.json`);
  fs.writeFileSync(filename, JSON.stringify(deploymentInfo, null, 2));

  console.log("\nDeployment info saved to:", filename);

  console.log("\nNext steps:");
  console.log("1. Update config.toml with contract address:", address);
  console.log("2. Run: ./scripts/setup_contract.sh");
  console.log("3. Fund the contract with initial capital");
  console.log("4. Run the bot: cargo run -- run");

  // Verify on BSCScan if API key is provided
  if (process.env.BSCSCAN_API_KEY) {
    console.log("\nVerifying contract on BSCScan...");
    try {
      await hre.run("verify:verify", {
        address: address,
        constructorArguments: [profitRecipient],
      });
      console.log("Contract verified successfully!");
    } catch (error) {
      console.log("Verification failed:", error.message);
      console.log("You can verify manually later using:");
      console.log(`npx hardhat verify --network ${hre.network.name} ${address} ${profitRecipient}`);
    }
  }
}

main()
  .then(() => process.exit(0))
  .catch((error) => {
    console.error(error);
    process.exit(1);
  });
