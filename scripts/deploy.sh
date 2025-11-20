#!/bin/bash
# Deployment script for ArbitrageExecutor contract

set -e

# Add Foundry to PATH
export PATH="$HOME/.foundry/bin:$PATH"

# Load environment variables
source .env

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo -e "${GREEN}=== ArbitrageExecutor Deployment Script ===${NC}"

# Check if Foundry is installed
if ! command -v forge &> /dev/null; then
    echo -e "${RED}Error: Foundry not found. Please install from https://book.getfoundry.sh/${NC}"
    exit 1
fi

# Check if private key is set
if [ -z "$PRIVATE_KEY" ]; then
    echo -e "${RED}Error: PRIVATE_KEY not set in .env${NC}"
    exit 1
fi

# Get profit recipient address
read -p "Enter profit recipient address (or press Enter to use deployer address): " PROFIT_RECIPIENT

if [ -z "$PROFIT_RECIPIENT" ]; then
    # Derive address from private key
    PROFIT_RECIPIENT=$(cast wallet address --private-key $PRIVATE_KEY)
    echo -e "${YELLOW}Using deployer address as profit recipient: $PROFIT_RECIPIENT${NC}"
fi

# Select network
echo ""
echo "Select network:"
echo "1) BSC Testnet"
echo "2) BSC Mainnet (use with caution!)"
read -p "Enter choice (1-2): " NETWORK_CHOICE

case $NETWORK_CHOICE in
    1)
        NETWORK="bsc_testnet"
        RPC_URL=$BSC_TESTNET_RPC_URL
        CHAIN_ID=97
        echo -e "${YELLOW}Deploying to BSC Testnet...${NC}"
        ;;
    2)
        NETWORK="bsc"
        RPC_URL=$BSC_RPC_URL
        CHAIN_ID=56
        echo -e "${RED}WARNING: Deploying to BSC MAINNET!${NC}"
        read -p "Are you sure? (yes/no): " CONFIRM
        if [ "$CONFIRM" != "yes" ]; then
            echo "Deployment cancelled."
            exit 0
        fi
        ;;
    *)
        echo -e "${RED}Invalid choice${NC}"
        exit 1
        ;;
esac

echo ""
echo -e "${GREEN}Deployment Configuration:${NC}"
echo "Network: $NETWORK"
echo "Chain ID: $CHAIN_ID"
echo "RPC URL: $RPC_URL"
echo "Profit Recipient: $PROFIT_RECIPIENT"
echo ""

read -p "Proceed with deployment? (yes/no): " PROCEED

if [ "$PROCEED" != "yes" ]; then
    echo "Deployment cancelled."
    exit 0
fi

# Deploy contract
echo ""
echo -e "${GREEN}Deploying ArbitrageExecutor contract...${NC}"

DEPLOY_OUTPUT=$(forge create contracts/ArbitrageExecutor.sol:ArbitrageExecutor \
    --rpc-url $RPC_URL \
    --private-key $PRIVATE_KEY \
    --constructor-args $PROFIT_RECIPIENT \
    --broadcast \
    --json)

# Extract contract address
# Try to use jq if available, otherwise use grep/sed
if command -v jq &> /dev/null; then
    CONTRACT_ADDRESS=$(echo $DEPLOY_OUTPUT | jq -r '.deployedTo')
else
    # Fallback: extract address using grep and sed
    CONTRACT_ADDRESS=$(echo $DEPLOY_OUTPUT | grep -o '"deployedTo":"0x[a-fA-F0-9]*"' | sed 's/"deployedTo":"\(0x[a-fA-F0-9]*\)"/\1/')
fi

if [ -z "$CONTRACT_ADDRESS" ] || [ "$CONTRACT_ADDRESS" == "null" ]; then
    echo -e "${RED}Deployment failed!${NC}"
    echo $DEPLOY_OUTPUT
    exit 1
fi

echo -e "${GREEN}Contract deployed successfully!${NC}"
echo "Contract Address: $CONTRACT_ADDRESS"

# Save deployment info
DEPLOYMENT_FILE="deployments/${NETWORK}_$(date +%Y%m%d_%H%M%S).json"
mkdir -p deployments

echo "{
  \"network\": \"$NETWORK\",
  \"chainId\": $CHAIN_ID,
  \"contractAddress\": \"$CONTRACT_ADDRESS\",
  \"profitRecipient\": \"$PROFIT_RECIPIENT\",
  \"deployedAt\": \"$(date -u +%Y-%m-%dT%H:%M:%SZ)\",
  \"deployer\": \"$(cast wallet address --private-key $PRIVATE_KEY)\"
}" > $DEPLOYMENT_FILE

echo "Deployment info saved to: $DEPLOYMENT_FILE"

# Update config file
echo ""
read -p "Update config.toml with deployed contract address? (yes/no): " UPDATE_CONFIG

if [ "$UPDATE_CONFIG" == "yes" ]; then
    if [ -f "config.toml" ]; then
        # Use sed to update arb_contract_address
        sed -i.bak "s/arb_contract_address = \".*\"/arb_contract_address = \"$CONTRACT_ADDRESS\"/" config.toml
        echo -e "${GREEN}config.toml updated${NC}"
    else
        echo -e "${YELLOW}config.toml not found. Please update manually.${NC}"
    fi
fi

# Verify contract (optional)
if [ ! -z "$BSCSCAN_API_KEY" ]; then
    echo ""
    read -p "Verify contract on BSCScan? (yes/no): " VERIFY

    if [ "$VERIFY" == "yes" ]; then
        echo "Verifying contract..."
        forge verify-contract \
            --chain-id $CHAIN_ID \
            --constructor-args $(cast abi-encode "constructor(address)" $PROFIT_RECIPIENT) \
            --etherscan-api-key $BSCSCAN_API_KEY \
            $CONTRACT_ADDRESS \
            contracts/ArbitrageExecutor.sol:ArbitrageExecutor

        echo -e "${GREEN}Verification submitted${NC}"
    fi
fi

echo ""
echo -e "${GREEN}=== Deployment Complete ===${NC}"
echo "Next steps:"
echo "1. Update config.toml with contract address: $CONTRACT_ADDRESS"
echo "2. Approve DEX routers using: ./scripts/setup_contract.sh"
echo "3. Fund the contract with initial capital"
echo "4. Run the bot with: cargo run -- run"
