use ethers::types::U256;

/// Calculate output amount using Uniswap V2 constant product formula
/// amountOut = (amountIn * 997 * reserveOut) / (reserveIn * 1000 + amountIn * 997)
/// This accounts for the 0.3% fee (997/1000)
pub fn get_amount_out(amount_in: U256, reserve_in: U256, reserve_out: U256, fee_bps: u64) -> Option<U256> {
    if amount_in.is_zero() || reserve_in.is_zero() || reserve_out.is_zero() {
        return None;
    }

    // Calculate fee multiplier (e.g., 30 bps = 0.3% = 997/1000)
    let fee_complement = 10000 - fee_bps;

    let amount_in_with_fee = amount_in.checked_mul(U256::from(fee_complement))?;
    let numerator = amount_in_with_fee.checked_mul(reserve_out)?;
    let denominator = reserve_in
        .checked_mul(U256::from(10000))?
        .checked_add(amount_in_with_fee)?;

    numerator.checked_div(denominator)
}

/// Calculate input amount needed to get a specific output
/// amountIn = (reserveIn * amountOut * 1000) / ((reserveOut - amountOut) * 997) + 1
#[allow(dead_code)]
pub fn get_amount_in(amount_out: U256, reserve_in: U256, reserve_out: U256, fee_bps: u64) -> Option<U256> {
    if amount_out.is_zero() || reserve_in.is_zero() || reserve_out.is_zero() {
        return None;
    }

    if amount_out >= reserve_out {
        return None;
    }

    let fee_complement = 10000 - fee_bps;

    let numerator = reserve_in
        .checked_mul(amount_out)?
        .checked_mul(U256::from(10000))?;

    let denominator = reserve_out
        .checked_sub(amount_out)?
        .checked_mul(U256::from(fee_complement))?;

    numerator.checked_div(denominator)?.checked_add(U256::one())
}

/// Calculate profit for a two-leg arbitrage (A -> B -> A)
/// Returns the net profit in token A after fees
pub fn calculate_two_leg_profit(
    amount_in: U256,
    reserve0_dex1: U256,
    reserve1_dex1: U256,
    reserve0_dex2: U256,
    reserve1_dex2: U256,
    fee_bps_dex1: u64,
    fee_bps_dex2: u64,
) -> Option<U256> {
    // First swap: A -> B on DEX1
    let amount_b = get_amount_out(amount_in, reserve0_dex1, reserve1_dex1, fee_bps_dex1)?;

    // Second swap: B -> A on DEX2
    let amount_out = get_amount_out(amount_b, reserve1_dex2, reserve0_dex2, fee_bps_dex2)?;

    // Calculate profit (can be negative)
    if amount_out > amount_in {
        Some(amount_out - amount_in)
    } else {
        Some(U256::zero())
    }
}

/// Apply slippage tolerance to an amount
/// Returns the minimum amount accounting for slippage
pub fn apply_slippage(amount: U256, slippage_bps: u64) -> U256 {
    let slippage_multiplier = 10000 - slippage_bps;
    amount
        .checked_mul(U256::from(slippage_multiplier))
        .and_then(|v| v.checked_div(U256::from(10000)))
        .unwrap_or(amount)
}

/// Calculate effective price impact for a swap
#[allow(dead_code)]
pub fn calculate_price_impact(
    amount_in: U256,
    reserve_in: U256,
    reserve_out: U256,
    fee_bps: u64,
) -> f64 {
    if reserve_in.is_zero() || reserve_out.is_zero() {
        return 0.0;
    }

    let amount_out = match get_amount_out(amount_in, reserve_in, reserve_out, fee_bps) {
        Some(amt) => amt,
        None => return 0.0,
    };

    // Price before trade
    let price_before = reserve_out.as_u128() as f64 / reserve_in.as_u128() as f64;

    // Reserves after trade
    let reserve_in_after = reserve_in + amount_in;
    let reserve_out_after = reserve_out - amount_out;

    // Price after trade
    let price_after = reserve_out_after.as_u128() as f64 / reserve_in_after.as_u128() as f64;

    // Impact as percentage
    ((price_after - price_before) / price_before).abs() * 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_amount_out() {
        // Reserves: 1000 tokenA, 2000 tokenB
        let reserve_in = U256::from(1000);
        let reserve_out = U256::from(2000);
        let amount_in = U256::from(100);

        let result = get_amount_out(amount_in, reserve_in, reserve_out, 30);
        assert!(result.is_some());

        // With 0.3% fee, expect approximately 181 tokenB
        let amount_out = result.unwrap();
        assert!(amount_out > U256::from(180) && amount_out < U256::from(182));
    }

    #[test]
    fn test_two_leg_profit() {
        // Simple arbitrage scenario
        let amount_in = U256::from(1000);
        let reserve0_dex1 = U256::from(10000);
        let reserve1_dex1 = U256::from(20000);
        let reserve0_dex2 = U256::from(20000);
        let reserve1_dex2 = U256::from(10000);

        let profit = calculate_two_leg_profit(
            amount_in,
            reserve0_dex1,
            reserve1_dex1,
            reserve0_dex2,
            reserve1_dex2,
            30,
            30,
        );

        assert!(profit.is_some());
    }

    #[test]
    fn test_slippage_application() {
        let amount = U256::from(1000);
        let result = apply_slippage(amount, 100); // 1% slippage
        assert_eq!(result, U256::from(990));
    }
}
