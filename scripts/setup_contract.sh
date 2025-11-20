#!/bin/bash
# Setup script for ArbitrageExecutor contract (approve routers, etc.)

set -e

# Add Foundry to PATH
export PATH="$HOME/.foundry/bin:$PATH"

source .env

GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

echo -e "${GREEN}=== ArbitrageExecutor Setup Script ===${NC}"

# Check for contract address
if [ -z "$1" ]; then
    echo "Usage: ./scripts/setup_contract.sh <contract_address> [network]"
    echo "Networks: bsc_testnet, bsc"
    exit 1
fi

CONTRACT_ADDRESS=$1
NETWORK=${2:-bsc_testnet}

# Set RPC URL based on network
case $NETWORK in
    bsc_testnet)
        RPC_URL=$BSC_TESTNET_RPC_URL
        ;;
    bsc)
        RPC_URL=$BSC_RPC_URL
        ;;
    *)
        echo "Unknown network: $NETWORK"
        exit 1
        ;;
esac

echo "Contract: $CONTRACT_ADDRESS"
echo "Network: $NETWORK"
echo "RPC: $RPC_URL"
echo ""

# PancakeSwap Router (BSC)
PANCAKE_ROUTER="0x10ED43C718714eb63d5aA57B78B54704E256024E"

# BiSwap Router (BSC)
BISWAP_ROUTER="0x3a6d8cA21D1CF76F653A67577FA0D27453350dD8"

echo -e "${GREEN}Approving DEX routers...${NC}"

# Approve PancakeSwap
echo "Approving PancakeSwap router: $PANCAKE_ROUTER"
cast send $CONTRACT_ADDRESS \
    "approveRouter(address)" \
    $PANCAKE_ROUTER \
    --rpc-url $RPC_URL \
    --private-key $PRIVATE_KEY

echo -e "${GREEN}PancakeSwap approved${NC}"

# Approve BiSwap
echo "Approving BiSwap router: $BISWAP_ROUTER"
cast send $CONTRACT_ADDRESS \
    "approveRouter(address)" \
    $BISWAP_ROUTER \
    --rpc-url $RPC_URL \
    --private-key $PRIVATE_KEY

echo -e "${GREEN}BiSwap approved${NC}"

echo ""
echo -e "${GREEN}Setup complete!${NC}"
echo "Approved routers:"
echo "  - PancakeSwap: $PANCAKE_ROUTER"
echo "  - BiSwap: $BISWAP_ROUTER"
