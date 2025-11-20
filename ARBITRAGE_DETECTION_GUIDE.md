# Arbitrage Detection Guide

## How the Bot Works

### 1. **Token Scanning**
The bot scans **7 high-volume tokens** for arbitrage opportunities:
- CAKE (PancakeSwap token)
- USDT (Tether stablecoin)
- BUSD (Binance USD)
- USDC (USD Coin)
- ETH (Wrapped Ethereum)
- BTCB (Wrapped Bitcoin)
- XVS (Venus token)

**Why only these?** WBNB and low-volume tokens don't work well with DexScreener's API.

### 2. **Price Discovery Process**

For each token pair (e.g., CAKE/USDT):

```
Step 1: Fetch CAKE prices from all DEXes
  ├─ PancakeSwap: $2.45
  ├─ BiSwap: $2.46
  ├─ ApeSwap: $2.44
  └─ BakerySwap: $2.47

Step 2: Fetch USDT prices from all DEXes
  ├─ PancakeSwap: $1.00
  ├─ BiSwap: $1.00
  └─ ApeSwap: $0.999

Step 3: Find arbitrage opportunities
  Compare ALL combinations:
  ├─ Buy CAKE on ApeSwap ($2.44) → Sell on BakerySwap ($2.47)
  │   └─ Gross profit: 1.2%
  │   └─ Deduct fees: -0.6% (swap fees)
  │   └─ Deduct slippage: -1.0%
  │   └─ Deduct gas: -$1.50
  │   └─ Net profit: -$0.30 ❌ NOT PROFITABLE
  └─ (Try all other DEX combinations...)
```

### 3. **Profit Calculation**

Every opportunity is evaluated with **complete cost breakdown**:

```
Gross Profit = (Sell Price - Buy Price) / Buy Price × Trade Amount

Total Costs = Swap Fee (Buy)    (typically 0.3%)
            + Swap Fee (Sell)   (typically 0.3%)
            + Slippage Cost     (1% of trade)
            + Gas Cost          (real BNB price × gas limit)

Net Profit = Gross Profit - Total Costs
```

**Profitability Criteria:**
- Net Profit must be > $0.10 USD
- Net Profit must be > 0.01%

### 4. **Why "No Opportunities Found"?**

Real arbitrage opportunities are **extremely rare** because:

1. **Professional Competition**
   - Thousands of MEV bots scanning 24/7
   - They execute in milliseconds
   - They front-run your transactions

2. **High Costs**
   - Swap fees: 0.6% (0.3% buy + 0.3% sell)
   - Slippage: ~1%
   - Gas: $1-5 per transaction
   - **Total overhead: ~2-3%**

3. **Market Efficiency**
   - DEXes sync prices quickly
   - Arbitrage bots keep prices aligned
   - Price differences rarely exceed 0.5%

4. **Current Detection**
   - You're scanning ~7-15 pairs every 5 seconds
   - Professional bots scan 1000+ pairs per second
   - They monitor mempool for instant detection

## Running Continuously

The bot now runs **continuously** (no 3-cycle limit):

```bash
cargo run --bin test_arbitrage_detector
```

**Scan frequency:** Every 5 seconds
**Tokens scanned:** 7-15 pairs (depending on DexScreener data availability)

Press `Ctrl+C` to stop.

## Improving Detection

### Option 1: Lower Profit Threshold
Edit `config.mainnet.toml`:
```toml
[trading]
min_profit_usd = 0.01      # Lower from $0.10
min_profit_percent = 0.001  # Lower from 0.01%
```

This will show more opportunities (even if barely profitable).

### Option 2: Scan More Tokens
Edit `src/detector/api_detector.rs` line 72:
```rust
let high_volume_tokens = vec!["CAKE", "USDT", "BUSD", "USDC", "ETH", "BTCB", "XVS", "LINK", "DOT"];
```

### Option 3: Faster Scanning
Edit `src/bin/test_arbitrage_detector.rs` line 133:
```rust
tokio::time::sleep(tokio::time::Duration::from_secs(2)).await; // Scan every 2 seconds
```

⚠️ **Warning:** Faster scanning = more API calls = higher rate limit risk

### Option 4: Use On-Chain Reserve Monitoring (Original Method)
The original bot monitors WebSocket events for real-time pool reserves:
```bash
cargo run --bin mev_arbitrage
```

This is **much faster** but requires:
- WebSocket RPC connection
- Higher infrastructure costs
- More complex setup

## Understanding the Output

```
📊 CAKE/USDT: Checking 3 DEXes for CAKE vs 2 DEXes for USDT
```
This means:
- Found CAKE prices on 3 DEXes
- Found USDT prices on 2 DEXes
- Will compare 3×2 = 6 combinations

```
✓ No profitable opportunities found this cycle.
```
This means:
- All 6 combinations were checked
- None met the profitability criteria after deducting all costs

## Realistic Expectations

**Typical Results:**
- 99%+ of scans find nothing
- Profitable opportunities: 0-5 per day
- Actually executable: 0-1 per day (after considering slippage, front-running)

**Professional MEV bots:**
- Scan 1000+ pairs/second
- Execute in <100ms
- Have direct RPC connections
- Use private mempools
- Still only find 10-20 opportunities/day

## Next Steps

1. **Keep it running for 24 hours** to see realistic detection rates
2. **Monitor DexScreener directly** to verify price differences exist
3. **Consider switching to on-chain monitoring** for sub-second detection
4. **Test with smaller profit thresholds** to see more (theoretical) opportunities
5. **Add Flashbots integration** to avoid being front-run

## Questions?

- **Q: Can I make this faster?**
  - A: Yes, but you'll hit API rate limits. Use WebSocket monitoring instead.

- **Q: Why am I not finding any opportunities?**
  - A: This is normal. Professional bots capture most opportunities in <100ms.

- **Q: Should I execute these trades?**
  - A: Only after thorough testing with small amounts. Most "paper profits" disappear due to slippage/front-running.
