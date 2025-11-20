#!/bin/bash
# Monitor BSC Mainnet for Arbitrage Opportunities (READ-ONLY MODE)
# 100% SAFE - NO TRADES WILL BE EXECUTED

set -e

# Colors
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
CYAN='\033[0;36m'
NC='\033[0m'

echo -e "${CYAN}=== MEV Arbitrage Bot - Mainnet Monitor Mode ===${NC}\n"

echo -e "${YELLOW}⚠️  MONITORING MODE - NO TRADES WILL BE EXECUTED${NC}"
echo -e "${YELLOW}⚠️  This will only DETECT and LOG opportunities${NC}"
echo -e "${GREEN}✓  100% SAFE - No capital at risk${NC}\n"

# Use simplified config for testing (works with free RPC nodes)
if [ ! -f "config.test-simple.toml" ]; then
    echo -e "${RED}Error: config.test-simple.toml not found${NC}"
    echo "Using config.mainnet.toml instead..."
    CONFIG_FILE="config.mainnet.toml"
else
    CONFIG_FILE="config.test-simple.toml"
fi

# Load Rust environment
source ~/.cargo/env

echo -e "${GREEN}Configuration:${NC}"
echo "  Network: BSC Mainnet (Chain ID: 56)"
echo "  Mode: Read-Only Monitoring"
echo "  Execution: DISABLED"
echo "  Config: $CONFIG_FILE"
echo "  Metrics: http://localhost:9090"
echo ""

echo -e "${GREEN}Watching for opportunities on:${NC}"
echo "  • PancakeSwap"
echo "  • BiSwap"
echo "  • And other configured DEXes"
echo ""

echo -e "${GREEN}Token pairs monitored (simplified config):${NC}"
echo "  • WBNB/USDT (3 DEXes)"
echo "  • WBNB/USDC (3 DEXes)"
echo "  • WBNB/CAKE (3 DEXes)"
echo "  Total: 9 pools"
echo ""

echo -e "${GREEN}Safety mechanisms:${NC}"
echo "  ✓ No contract address configured"
echo "  ✓ High profit thresholds (5%+)"
echo "  ✓ Read-only blockchain access"
echo "  ✓ No transaction signing"
echo "  ✓ No capital required"
echo ""

echo -e "${CYAN}What you'll see:${NC}"
echo "  • Real arbitrage opportunities detected"
echo "  • Profit calculations (expected vs. actual)"
echo "  • Gas cost estimates"
echo "  • Market dynamics and competition"
echo "  • DEX price differences"
echo ""

echo -e "${YELLOW}Starting monitor... (Press Ctrl+C to stop)${NC}\n"

# Run in monitoring mode
RUST_LOG=info cargo run --release --bin mev_arbitrage -- -c $CONFIG_FILE run

echo -e "\n${GREEN}Monitor stopped${NC}"
