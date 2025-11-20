#!/bin/bash
# Test script for Solidity contracts using Foundry

set -e

GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m'

echo -e "${GREEN}=== Running Foundry Tests ===${NC}"

# Check if Foundry is installed
if ! command -v forge &> /dev/null; then
    echo -e "${RED}Error: Foundry not found. Install from https://book.getfoundry.sh/${NC}"
    exit 1
fi

# Install dependencies
echo -e "${YELLOW}Installing dependencies...${NC}"
forge install foundry-rs/forge-std --no-commit
forge install OpenZeppelin/openzeppelin-contracts --no-commit

# Run tests
echo -e "${YELLOW}Running tests...${NC}"
forge test -vvv

# Run with gas report
echo ""
echo -e "${YELLOW}Running gas report...${NC}"
forge test --gas-report

# Run coverage (optional)
echo ""
read -p "Run coverage report? (yes/no): " RUN_COVERAGE

if [ "$RUN_COVERAGE" == "yes" ]; then
    echo -e "${YELLOW}Generating coverage report...${NC}"
    forge coverage
fi

echo ""
echo -e "${GREEN}Tests complete!${NC}"
