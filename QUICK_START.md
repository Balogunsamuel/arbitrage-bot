# Quick Start Guide

## Prerequisites
- Rust installed (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- BSC wallet with private key
- `.env` file configured

## Setup (5 minutes)

### 1. Clone & Configure
```bash
# Navigate to project
cd /home/odernix/web3/abritrage-bot-flashbot

# Copy environment template
cp .env.example .env

# Edit and add your private key
nano .env
# Add: PRIVATE_KEY=your_key_here
```

### 2. Verify Configuration
```bash
# Check config is valid
cargo run --bin mev_arbitrage -- --config config.mainnet.toml check
```

**Expected output**:
```
✓ Configuration file is valid!
✓ Network: BSC Mainnet
✓ Number of DEXes: 6
✓ Number of token pairs: 53
```

### 3. Build
```bash
# Build release version (optimized)
cargo build --release
```

## Running the Bot

### Production Mode (Mainnet)
```bash
./target/release/mev_arbitrage --config config.mainnet.toml run
```

### Test Mode (Simulation Only)
```bash
# The bot is already in simulation mode (arb_contract_address = 0x0000...)
# It will detect opportunities but NOT execute real trades
./target/release/mev_arbitrage --config config.mainnet.toml run
```

## What to Expect

### Normal Output
```
INFO mev_arbitrage: MEV Arbitrage Bot v0.1.0
INFO mev_arbitrage: Network: BSC Mainnet (Chain ID: 56)
INFO mev_arbitrage::watcher: Monitoring 53 token pairs across 6 DEXes
INFO mev_arbitrage::detector: Opportunity detected! Strategy: TwoLeg, Profit: 5.2%
INFO mev_arbitrage::executor: Simulation successful. Expected profit: 0.82 BNB
```

### Signs of Success
- ✅ **No "limit exceeded" errors** (rate limiting working)
- ✅ **"Skipping duplicate opportunity"** messages (deduplication working)
- ✅ **Profit percentages < 100%** (filtering working)
- ✅ **Steady flow, not bursts** (rate limiting working)

### Red Flags (Should NOT See)
- ❌ `ERROR: (code: -32005, message: limit exceeded)` - RPC rate limiting issue
- ❌ Profit > 100% - Bad data filtering issue
- ❌ Same opportunity ID repeated 50+ times - Deduplication issue

## Quick Troubleshooting

### Issue: "PRIVATE_KEY not set in environment"
```bash
# Make sure .env file exists and contains:
echo "PRIVATE_KEY=your_key_here" > .env
```

### Issue: RPC Timeout
```bash
# Check internet connection
ping bsc-dataseed1.binance.org

# Try different RPC in config.mainnet.toml
# Uncomment different rpc_url from the list
```

### Issue: Too Many Logs
```bash
# Filter to only errors and important info
./target/release/mev_arbitrage --config config.mainnet.toml run 2>&1 | grep -E "ERROR|WARN|Profitable"
```

## Stopping the Bot

```bash
# Ctrl+C to stop gracefully

# Or kill by process
pkill mev_arbitrage
```

## Key Features Enabled

1. **Rate Limiting**: 10 RPC calls/sec, 2 executions/sec
2. **Deduplication**: 30-second cache prevents re-execution
3. **Profit Filtering**: Only < 100% profit opportunities
4. **RPC Fallback**: 8 BSC endpoints for high availability
5. **Simulation Mode**: Safe testing without real trades

## Next Steps

### Enable Real Trading (⚠️ Use at your own risk)
1. Deploy arbitrage contract: `cargo run --bin deploy`
2. Update `arb_contract_address` in config.mainnet.toml
3. Ensure wallet has BNB for gas
4. **Test on testnet first!**

### Optimize Settings
- Adjust rate limits in `src/executor/mod.rs:50-54`
- Adjust profit thresholds in `config.mainnet.toml`
- Add more token pairs to monitor

### Monitor Performance
```bash
# Count opportunities per minute
./target/release/mev_arbitrage run 2>&1 | grep "Opportunity detected" | wc -l

# Watch profit calculations
./target/release/mev_arbitrage run 2>&1 | grep "PROFITABLE ARBITRAGE"
```

## Configuration Files

- **config.mainnet.toml** - BSC mainnet settings (53 pairs, 6 DEXes)
- **.env** - Private keys and secrets (NEVER commit!)
- **config.test-simple.toml** - Test configuration

## Important Notes

⚠️ **Simulation Mode**: Bot is configured to NOT execute real trades by default
- `arb_contract_address = "0x0000000000000000000000000000000000000000"`
- Safe for testing and monitoring

⚠️ **Gas Costs**: Real arbitrage execution costs gas - ensure profitability

⚠️ **Competition**: MEV is highly competitive - most opportunities are taken quickly

## Support

- **Full Documentation**: See [UPGRADE_SUMMARY.md](UPGRADE_SUMMARY.md)
- **Technical Details**: See [RATE_LIMITING_FIXES.md](RATE_LIMITING_FIXES.md)
- **Issues**: Check logs and compare to expected output above

---

**Ready to run!** Execute: `./target/release/mev_arbitrage --config config.mainnet.toml run`
