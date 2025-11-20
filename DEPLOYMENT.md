# Deployment Guide

Complete step-by-step guide for deploying and running the MEV Arbitrage Bot on BSC Testnet and Mainnet.

## Table of Contents

1. [Prerequisites](#prerequisites)
2. [Initial Setup](#initial-setup)
3. [Deploy Smart Contract](#deploy-smart-contract)
4. [Configure the Bot](#configure-the-bot)
5. [Testing on Testnet](#testing-on-testnet)
6. [Mainnet Monitoring (Safe)](#mainnet-monitoring-safe)
7. [Production Deployment](#production-deployment)
8. [Monitoring & Maintenance](#monitoring--maintenance)
9. [Troubleshooting](#troubleshooting)
10. [Emergency Procedures](#emergency-procedures)

## Prerequisites

### Required Tools
- Rust 1.70+ ([install](https://rustup.rs/))
- Foundry ([install](https://book.getfoundry.sh/getting-started/installation))
- Redis ([install](https://redis.io/docs/getting-started/installation/))
- Git

### Required Accounts
- EVM wallet with private key
- RPC provider (Alchemy, Infura, QuickNode, or public RPC)
- (Optional) BSCScan API key for contract verification
- (Optional) Flashbots auth wallet
- (Optional) Tenderly account for advanced simulation

### Minimum Capital
- **Testnet**: Get free testnet tokens from faucet
- **Mainnet**: Recommended starting capital:
  - BSC: 0.1-1 BNB for gas + arbitrage capital
  - Ethereum: 0.5-2 ETH for gas + arbitrage capital

## Initial Setup

### 1. Clone and Install

```bash
# Clone repository
git clone <repository_url>
cd mev_arbitrage

# Install dependencies
make install

# Or manually:
cargo build
forge install
```

### 2. Configure Environment

```bash
# Create .env file
cp .env.example .env

# Edit .env with your values
nano .env
```

Add your private key (without 0x prefix):
```bash
PRIVATE_KEY=your_private_key_here
BSC_TESTNET_RPC_URL=https://data-seed-prebsc-1-s1.binance.org:8545
BSC_RPC_URL=https://bsc-dataseed1.binance.org
```

**Security**: Ensure `.env` is in `.gitignore`!

### 3. Configure Bot Settings

```bash
# Create config file
cp config.example.toml config.toml

# Edit configuration
nano config.toml
```

Key settings to adjust:
```toml
[network]
name = "BSC Testnet"
chain_id = 97

[trading]
min_profit_usd = 5.0         # Lower for testing
min_profit_percent = 0.5     # Adjust based on competition
max_gas_price_gwei = 5       # Set based on network
```

### 4. Start Redis

```bash
# macOS
brew services start redis

# Linux
sudo systemctl start redis

# Verify
redis-cli ping  # Should return PONG
```

## Deploy Smart Contract

### Option 1: Remix IDE (Recommended)

This is the most reliable method, especially in WSL environments.

1. **Open Remix IDE**: https://remix.ethereum.org

2. **Create Contract File**:
   - File Explorer → Create new file: `ArbitrageExecutor.sol`
   - Copy contents from `contracts/ArbitrageExecutor.sol`

3. **Install Dependencies**:
   - Plugin Manager → Install "OpenZeppelin Contracts"
   - Or manually import the files

4. **Compile Contract**:
   - Solidity Compiler tab
   - Select compiler version: 0.8.20
   - Click "Compile ArbitrageExecutor.sol"

5. **Deploy Contract**:
   - Deploy & Run tab
   - Environment: "Injected Provider - MetaMask"
   - Connect MetaMask to BSC Testnet (or Mainnet for production)
   - Enter constructor parameter: Your profit recipient address
   - Click "Deploy"
   - Confirm transaction in MetaMask

6. **Save Contract Address**:
   - Copy the deployed contract address
   - You'll need this for configuration

### Approve DEX Routers

After deployment, approve DEX routers:

**In Remix IDE**:
1. "At Address" section → Enter your deployed contract address
2. Click "At Address"
3. Find `approveRouter` function
4. Call it with each router address:

**BSC Mainnet Routers**:
```
PancakeSwap: 0x10ED43C718714eb63d5aA57B78B54704E256024E
BiSwap:      0x3a6d8cA21D1CF76F653A67577FA0D27453350dD8
```

**BSC Testnet Routers**:
```
PancakeSwap: 0xD99D1c33F9fC3444f8101754aBC46c52416550D1
BiSwap:      0x3a6d8cA21D1CF76F653A67577FA0D27453350dD8
```

## Configure the Bot

### 1. Get Testnet Tokens (For Testing)

**BSC Testnet Faucet:**
```
https://testnet.bnbchain.org/faucet-smart
```

Request tBNB to your wallet address.

### Step 3: Verify Contract (Optional)

If you have a BSCScan API key:

```bash
# The deploy script will ask if you want to verify
# Or manually:
forge verify-contract \
    --chain-id 97 \
    --constructor-args $(cast abi-encode "constructor(address)" 0xYourRecipient) \
    --etherscan-api-key $BSCSCAN_API_KEY \
    0xContractAddress \
    contracts/ArbitrageExecutor.sol:ArbitrageExecutor
```

### Step 4: Setup Contract

```bash
chmod +x scripts/setup_contract.sh
./scripts/setup_contract.sh 0xYourContractAddress bsc_testnet
```

This approves DEX routers.

### Step 5: Update Config

Update `config.toml`:
```toml
[trading]
arb_contract_address = "0xYourContractAddress"
```

### Step 6: Verify Setup

```bash
# Check configuration
cargo run -- check

# Test database
cargo run -- test-db
```

### Step 7: Test in Simulation Mode

```bash
# Run without executing real transactions
cargo run -- run --simulate
```

Monitor output for:
- WebSocket connection success
- Pool updates
- Opportunity detection

Leave running for 10-30 minutes to observe opportunities.

### Step 8: Execute Test Arbitrage

If opportunities are detected:

```bash
# Run in production mode (on testnet)
cargo run -- run
```

**First transaction checklist:**
- Monitor logs for execution
- Check wallet for gas usage
- Verify contract balance changes
- Review profit recipient balance

## Testing on Testnet

Follow the configuration steps above, then:

### Run in Simulation Mode

```bash
./run_testnet.sh
```

This will monitor BSC Testnet and detect opportunities without executing trades.

## Mainnet Monitoring (Safe)

Before deploying capital, monitor mainnet opportunities risk-free:

### 1. Safe Monitoring Setup

The bot can monitor BSC Mainnet WITHOUT executing trades using these safety mechanisms:

- Zero contract address (prevents execution)
- High profit thresholds (additional safety)
- Read-only mode

### 2. Start Monitoring

```bash
./run_mainnet.sh
```

This is **100% safe** because:
- No contract address configured
- High profit thresholds (5%)
- Read-only operations
- No capital at risk
- No transactions sent

### 3. What You'll Learn

The monitor will log:
- Frequency of arbitrage opportunities
- Typical profit ranges
- Best token pairs and DEX combinations
- Gas cost impact on profitability
- Competition analysis

Let it run for 24+ hours to collect meaningful data.

### 4. Analyze the Data

Use the logged data to:
- Optimize profit thresholds
- Select best token pairs
- Choose optimal DEXes
- Determine if mainnet trading is profitable

## Production Deployment

⚠️ **DANGER ZONE** - Real money involved!

### Pre-Deployment Checklist

- [ ] Tested extensively on testnet
- [ ] Verified profitable opportunities exist
- [ ] Reviewed gas settings
- [ ] Checked all contract approvals
- [ ] Tested emergency withdrawal
- [ ] Set up monitoring/alerts
- [ ] Backed up private keys securely
- [ ] Funded wallet with gas + capital

### Mainnet Deployment

1. **Update config.toml for mainnet:**

```toml
[network]
name = "BSC Mainnet"
rpc_url = "https://bsc-dataseed1.binance.org"
ws_url = "wss://bsc-ws-node.nariox.org:443"
chain_id = 56

[trading]
min_profit_usd = 10.0        # Higher threshold
min_profit_percent = 1.0     # More conservative
max_gas_price_gwei = 5       # Adjust to current rates
```

2. **Deploy contract:**

```bash
./scripts/deploy.sh
# Choose option 2 (BSC Mainnet)
# Confirm you understand the risks
```

3. **Setup contract:**

```bash
./scripts/setup_contract.sh 0xContractAddress bsc
```

4. **Fund the contract:**

Transfer capital to the contract or your wallet (depending on your setup).

5. **Start bot:**

```bash
# First run in simulation to verify
cargo run --release -- run --simulate

# Then run for real
cargo run --release -- run
```

## Running the Bot

### Production Deployment Options

#### Option 1: Screen Session (Simple)

```bash
# Start screen session
screen -S arbitrage

# Run bot
cargo run --release -- run

# Detach: Ctrl+A, D
# Reattach: screen -r arbitrage
```

#### Option 2: Systemd Service (Recommended)

Create `/etc/systemd/system/mev-arbitrage.service`:

```ini
[Unit]
Description=MEV Arbitrage Bot
After=network.target redis.service

[Service]
Type=simple
User=your_user
WorkingDirectory=/path/to/mev_arbitrage
ExecStart=/home/your_user/.cargo/bin/cargo run --release -- run
Restart=always
RestartSec=10

[Install]
WantedBy=multi-user.target
```

Enable and start:
```bash
sudo systemctl enable mev-arbitrage
sudo systemctl start mev-arbitrage
sudo systemctl status mev-arbitrage

# View logs
sudo journalctl -u mev-arbitrage -f
```

#### Option 3: Docker (Containerized)

```bash
# Build image
docker build -t mev-arbitrage .

# Run container
docker run -d \
    --name arbitrage-bot \
    --env-file .env \
    -v $(pwd)/config.toml:/app/config.toml \
    -v $(pwd)/logs:/app/logs \
    --restart unless-stopped \
    mev-arbitrage
```

### Command Reference

```bash
# Check config
cargo run -- check

# Run simulation mode
cargo run -- run --simulate

# Run production
cargo run -- run

# View stats
cargo run -- stats

# Custom config
cargo run -- --config custom.toml run
```

## Monitoring

### Logs

```bash
# Follow logs
tail -f logs/arbitrage.log

# Search for opportunities
grep "Opportunity detected" logs/arbitrage.log

# Check executions
grep "Execution successful" logs/arbitrage.log
```

### Metrics (Prometheus)

Access: `http://localhost:9090/metrics`

Key metrics:
- `arb_opportunities_detected_total`
- `arb_opportunities_executed_total`
- `arb_total_profit_usd`
- `arb_gas_used`

### Grafana Dashboard (Optional)

1. Install Grafana
2. Add Prometheus data source
3. Import dashboard for MEV bot metrics
4. Set up alerts for:
   - Execution failures
   - Low profit rates
   - High gas usage

### Health Checks

```bash
# Check Redis
redis-cli ping

# Check RPC
curl -X POST -H "Content-Type: application/json" \
  --data '{"jsonrpc":"2.0","method":"eth_blockNumber","params":[],"id":1}' \
  $RPC_URL

# Check WebSocket
wscat -c $WS_URL

# Check metrics endpoint
curl http://localhost:9090/metrics
```

## Troubleshooting

### No Opportunities Detected

**Causes:**
- Low liquidity in configured pairs
- Profit thresholds too high
- DEX fees eating profit
- High competition

**Solutions:**
```toml
# Lower profit threshold (testing only)
min_profit_usd = 1.0
min_profit_percent = 0.1

# Add more token pairs
[[trading.token_pairs]]
# ... add popular pairs

# Add more DEXes
[[trading.dexes]]
# ... add more DEXes
```

### Transactions Failing

**Check:**
1. Contract has token approvals
2. Wallet has sufficient gas
3. Slippage settings appropriate
4. Router addresses correct

**Debug:**
```bash
# Check approvals
cast call $CONTRACT_ADDRESS "approvedRouters(address)" $ROUTER_ADDRESS

# Simulate transaction
forge script script/Simulate.s.sol
```

### High Gas Costs

**Solutions:**
- Increase `min_profit_usd` to cover gas
- Use Flashbots (no failed tx costs)
- Optimize `max_gas_price_gwei`
- Wait for lower network congestion

### WebSocket Disconnections

**Solutions:**
- Use reliable RPC provider
- Implement reconnection logic
- Use multiple WS endpoints
- Fall back to HTTP polling

### Memory Issues

**If bot uses too much RAM:**
```toml
# Reduce pool update history
# Reduce opportunity cache size
# Enable Redis to offload memory
```

## Best Practices

### Security
1. Use hardware wallet for large funds
2. Separate hot wallet (bot) from cold storage
3. Limit funds in hot wallet
4. Regular security audits
5. Monitor for unusual activity

### Operations
1. Start with small capital
2. Test in simulation first
3. Gradually increase thresholds
4. Monitor metrics daily
5. Keep software updated
6. Have rollback plan

### Performance
1. Use VPS near exchange servers
2. Optimize network latency
3. Use WebSocket over RPC
4. Enable Redis caching
5. Monitor and tune continuously

## Emergency Procedures

### Stop Bot Immediately

```bash
# If using screen
screen -r arbitrage
# Press Ctrl+C

# If using systemd
sudo systemctl stop mev-arbitrage

# If using Docker
docker stop arbitrage-bot
```

### Emergency Withdrawal

```bash
# Withdraw tokens from contract
cast send $CONTRACT_ADDRESS \
    "emergencyWithdraw(address,uint256)" \
    $TOKEN_ADDRESS \
    $AMOUNT \
    --rpc-url $RPC_URL \
    --private-key $PRIVATE_KEY

# Withdraw ETH/BNB
cast send $CONTRACT_ADDRESS \
    "emergencyWithdrawETH()" \
    --rpc-url $RPC_URL \
    --private-key $PRIVATE_KEY
```

## Support

- GitHub Issues: Report bugs
- Documentation: This guide + README.md
- Logs: Check `logs/arbitrage.log`

---

**Good luck and happy arbitraging! 🚀**
