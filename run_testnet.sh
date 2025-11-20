#!/bin/bash
# Run MEV Arbitrage Bot on BSC Testnet (Simulation Mode)

set -e

# Colors
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
NC='\033[0m'

echo -e "${CYAN}=== MEV Arbitrage Bot - BSC Testnet Simulation ===${NC}\n"

# Check if .env exists
if [ ! -f .env ]; then
    echo -e "${YELLOW}Warning: .env file not found${NC}"
    echo "Create .env with your PRIVATE_KEY for best results"
    echo "Or continue for read-only monitoring"
fi

# Check Redis (optional)
if command -v redis-cli &> /dev/null; then
    if redis-cli ping &> /dev/null; then
        echo -e "${GREEN}✓ Redis is running${NC}"
    else
        echo -e "${YELLOW}! Redis not running (optional)${NC}"
    fi
fi

# Load Rust environment
source ~/.cargo/env

echo -e "\n${GREEN}Configuration:${NC}"
echo "  Network: BSC Testnet (Chain ID: 97)"
echo "  Mode: Simulation (Safe - No Real Trades)"
echo "  Config: config.toml"
echo ""

echo -e "${GREEN}What this does:${NC}"
echo "  • Connects to BSC Testnet"
echo "  • Monitors liquidity pools in real-time"
echo "  • Detects arbitrage opportunities"
echo "  • Simulates transactions"
echo "  • Logs results"
echo "  • DOES NOT execute real trades"
echo ""

echo -e "${YELLOW}Starting bot in simulation mode...${NC}\n"

# Run the bot
RUST_LOG=info cargo run --release --bin mev_arbitrage -- run

echo -e "\n${GREEN}Bot stopped${NC}"
