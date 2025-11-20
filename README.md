# MEV Arbitrage Bot

A production-ready, high-performance arbitrage bot for EVM-compatible chains (BSC, Ethereum) built with Rust and Solidity. Features atomic swap execution, real-time market monitoring, Flashbots integration, and comprehensive safety mechanisms.

## Features

- **Multi-Chain Support**: Works on BSC and Ethereum (easily extensible to other EVM chains)
- **Atomic Execution**: Solidity contract ensures all-or-nothing trades
- **Two-Leg Arbitrage**: A → B → A trades across different DEXes
- **Real-Time Monitoring**: WebSocket-based pool watching for instant opportunity detection
- **Simulation Mode**: Test trades before execution (Tenderly/local fork support)
- **Safety First**: Slippage protection, gas optimization, emergency withdrawal
- **Production Monitoring**: Prometheus metrics, structured logging, Redis state management

## Quick Start

### Prerequisites

- Rust 1.70+ ([install](https://rustup.rs/))
- Foundry ([install](https://book.getfoundry.sh/getting-started/installation))
- Redis ([install](https://redis.io/docs/getting-started/installation/))
- EVM wallet with private key
- RPC provider (Alchemy, Infura, QuickNode, or public RPC)

### 1. Clone and Install

```bash
git clone <repository_url>
cd abritrage-bot-flashbot

# Install Rust dependencies
cargo build --release

# Install Solidity dependencies
forge install
```

### 2. Configure Environment

```bash
# Create .env file
cp .env.example .env

# Edit .env and add your private key (without 0x prefix)
# PRIVATE_KEY=your_private_key_here
```

**IMPORTANT**: Never commit `.env` to git!

### 3. Start Redis

```bash
# macOS
brew services start redis

# Linux
sudo systemctl start redis

# Verify
redis-cli ping  # Should return PONG
```

### 4. Deploy Contract

Deploy the ArbitrageExecutor contract using Remix IDE:

1. Go to https://remix.ethereum.org
2. Create new file: `contracts/ArbitrageExecutor.sol`
3. Copy contract code from your local file
4. Install OpenZeppelin v5 dependencies
5. Compile with Solidity 0.8.20
6. Deploy using MetaMask (select BSC Testnet or Mainnet)
7. Enter your profit recipient address as constructor argument
8. Save the deployed contract address

### 5. Configure Bot

```bash
# Copy example config
cp config.example.toml config.toml

# Edit config.toml and update:
# - arb_contract_address (your deployed contract)
# - Network settings (RPC URL, WebSocket URL, chain ID)
# - Profit thresholds
```

### 6. Approve DEX Routers

In Remix IDE, call the `approveRouter` function with each DEX router address:

- PancakeSwap (BSC Mainnet): `0x10ED43C718714eb63d5aA57B78B54704E256024E`
- PancakeSwap (BSC Testnet): `0xD99D1c33F9fC3444f8101754aBC46c52416550D1`
- BiSwap: `0x3a6d8cA21D1CF76F653A67577FA0D27453350dD8`

### 7. Run in Simulation Mode

```bash
# Test without executing real transactions
./run_testnet.sh
```

This will:
- Detect arbitrage opportunities
- Simulate transactions
- Log potential profits
- **NOT execute real trades**

Perfect for testing and validation!

### 8. Run on Mainnet (Monitor Only)

```bash
# Monitor real opportunities on BSC Mainnet without trading
./run_mainnet.sh
```

This is 100% safe - it only detects and logs opportunities, never executes trades.

## Project Structure

```
abritrage-bot-flashbot/
├── src/                      # Rust source code
│   ├── main.rs              # Entry point
│   ├── config.rs            # Configuration management
│   ├── watcher/             # Pool monitoring via WebSocket
│   ├── detector/            # Arbitrage detection algorithms
│   ├── simulator/           # Transaction simulation
│   ├── builder/             # Transaction & bundle construction
│   ├── flashbots/           # Flashbots relay client
│   ├── executor/            # Transaction signing & execution
│   ├── db/                  # Redis state management
│   ├── metrics/             # Prometheus metrics
│   └── utils/               # Math helpers, types
├── contracts/
│   └── ArbitrageExecutor.sol # Atomic arbitrage contract
├── test/
│   └── ArbitrageExecutor.t.sol # Foundry tests
├── config.example.toml       # Configuration template
├── .env.example              # Environment variables template
├── run_testnet.sh            # Run on testnet (simulation)
└── run_mainnet.sh            # Monitor mainnet (read-only)
```

## Configuration

### config.toml Structure

```toml
[network]
name = "BSC Mainnet"
rpc_url = "https://bsc-dataseed1.binance.org"
ws_url = "wss://bsc-ws-node.nariox.org:443"
chain_id = 56

[trading]
min_profit_usd = 10.0           # Minimum profit in USD
min_profit_percent = 1.0         # Minimum profit percentage
max_gas_price_gwei = 5           # Maximum gas price
gas_limit = 500000               # Gas limit per transaction
slippage_tolerance = 0.01        # 1% slippage tolerance
arb_contract_address = "0x..."   # Your deployed contract

[[trading.dexes]]
name = "PancakeSwap"
router_address = "0x10ED43C718714eb63d5aA57B78B54704E256024E"
factory_address = "0xcA143Ce32Fe78f1f7019d7d551a6402fC5350c73"
fee_bps = 25  # 0.25% fee

[[trading.token_pairs]]
[trading.token_pairs.token0]
symbol = "WBNB"
address = "0xbb4CdB9CBd36B01bD1cBaEBF2De08d9173bc095c"
decimals = 18

[trading.token_pairs.token1]
symbol = "BUSD"
address = "0xe9e7CEA3DedcA5984780Bafc599bD69ADd087D56"
decimals = 18
```

## Usage

### Testnet Simulation

```bash
# Run on BSC Testnet with simulation mode
./run_testnet.sh
```

This mode:
- Connects to BSC Testnet
- Monitors liquidity pools
- Detects opportunities
- Simulates transactions
- **Does NOT execute trades**

### Mainnet Monitoring (Safe)

```bash
# Monitor real opportunities on BSC Mainnet
./run_mainnet.sh
```

This mode:
- Connects to BSC Mainnet
- Monitors real liquidity pools
- Detects real opportunities
- Logs all findings
- **NEVER executes trades** (no contract address configured)

Perfect for:
- Understanding market dynamics
- Testing detection algorithms
- Identifying profitable parameters
- Building confidence before deploying capital

### Production Trading (Advanced Users Only)

Once you've thoroughly tested and are ready to trade with real funds:

1. Deploy contract to mainnet
2. Update `config.toml` with mainnet contract address
3. Fund the contract
4. Lower profit thresholds to realistic values
5. Run: `cargo run --release -- run`

**WARNING**: This executes real transactions and costs gas!

## Monitoring

### Prometheus Metrics

When `metrics_enabled = true` in config:

Access metrics at: `http://localhost:9090/metrics`

Available metrics:
- `arb_opportunities_detected_total` - Opportunities found
- `arb_opportunities_executed_total` - Successful executions
- `arb_total_profit_usd` - Total profit
- `arb_gas_used` - Gas usage histogram
- `arb_pools_watched` - Number of monitored pools

### Logs

Logs are written to:
- Console (stdout)
- File (if `log_file` configured)

Log levels: `trace`, `debug`, `info`, `warn`, `error`

## Smart Contract

### ArbitrageExecutor.sol

The atomic arbitrage contract includes:

- **executeArbitrage()** - Two-leg arbitrage (A → B → A)
- **executeTriangularArbitrage()** - Three-leg arbitrage (A → B → C → A)
- **approveRouter()** - Approve DEX routers
- **emergencyWithdraw()** - Emergency token withdrawal
- **emergencyWithdrawETH()** - Emergency native token withdrawal

Safety features:
- ReentrancyGuard protection
- Owner-only execution
- Slippage protection
- Atomic execution (all-or-nothing)

## Testing

### Test Rust Components

```bash
cargo test
```

### Test Solidity Contracts

```bash
forge test -vvv                # Run tests with verbose output
forge test --gas-report        # With gas usage report
forge coverage                 # Generate coverage report
```

## Security Considerations

### Private Keys
- **NEVER** hardcode private keys
- Use `.env` file (excluded from git)
- Consider using hardware wallets for production
- Rotate keys regularly

### Contract Safety
- Emergency withdrawal function
- Owner-only execution
- Router approval system
- Slippage protection
- Atomic execution (all-or-nothing)

### Operational Security
- Start with testnet
- Use simulation mode extensively
- Monitor gas prices
- Set conservative profit thresholds
- Keep software updated

## Common Issues & Solutions

### Issue: "WebSocket connection failed"
**Solution**: Check `ws_url` in config, ensure network is accessible, or use HTTP-only mode

### Issue: "No opportunities detected"
**Solution**:
- Verify WebSocket connection
- Check token pairs are correct
- Ensure sufficient liquidity in pools
- Lower profit thresholds (for testing)

### Issue: "Redis connection failed"
**Solution**:
- Start Redis: `redis-server`
- Or disable: `enabled = false` in `[database]`

### Issue: "Transaction reverted"
**Solution**:
- Check router approvals
- Verify contract is funded
- Increase slippage tolerance
- Ensure gas price is appropriate

## Extending the Bot

### Add New DEX

1. Add to `config.toml`:
```toml
[[trading.dexes]]
name = "NewDEX"
router_address = "0x..."
factory_address = "0x..."
fee_bps = 30
```

2. Approve router in Remix or via cast

3. Restart bot

### Add Triangular Arbitrage

The contract already supports it! Just call:
```solidity
executor.executeTriangularArbitrage(
    [tokenA, tokenB, tokenC, tokenA],
    [router1, router2, router3],
    amountIn,
    minAmountOut
)
```

Detection logic can be added to `detector/` module.

## Performance

### Benchmarks
- Pool update latency: <100ms
- Opportunity detection: <50ms
- Transaction simulation: <500ms
- Bundle submission: <200ms

### Tips for Production
1. Use VPS near exchange servers (lower latency)
2. WebSocket over RPC for faster updates
3. Optimize gas prices dynamically
4. Multiple token pairs increase opportunities
5. Redis caching for pool state

## Contributing

Contributions welcome! Please:
1. Fork the repository
2. Create feature branch
3. Add tests
4. Submit pull request

## License

MIT License - see LICENSE file

## Disclaimer

This software is for educational purposes. Arbitrage trading carries financial risk. Always test thoroughly on testnets before using real funds. The authors are not responsible for any financial losses.

## Support

- Documentation: This README + DEPLOYMENT.md
- Issues: GitHub Issues
- BSC Testnet Faucet: https://testnet.bnbchain.org/faucet-smart
- BSCScan: https://bscscan.com / https://testnet.bscscan.com

---

**Built for the MEV community**

*Last updated: 2025*
