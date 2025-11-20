pub mod math;
pub mod types;
pub mod rate_limiter;
pub mod dedup;

use ethers::types::{Address, U256};

/// Convert U256 to f64 with decimals consideration
pub fn u256_to_f64(value: U256, decimals: u8) -> f64 {
    let divisor = 10_u128.pow(decimals as u32);
    let value_u128 = value.as_u128();
    value_u128 as f64 / divisor as f64
}

/// Convert f64 to U256 with decimals consideration
#[allow(dead_code)]
pub fn f64_to_u256(value: f64, decimals: u8) -> U256 {
    let multiplier = 10_u128.pow(decimals as u32);
    let scaled = (value * multiplier as f64) as u128;
    U256::from(scaled)
}

/// Format address for logging
#[allow(dead_code)]
pub fn format_address(addr: &Address) -> String {
    format!("0x{:x}", addr)
}

/// Calculate percentage change
#[allow(dead_code)]
pub fn percentage_change(old: f64, new: f64) -> f64 {
    if old == 0.0 {
        return 0.0;
    }
    ((new - old) / old) * 100.0
}

/// Validate Ethereum address
#[allow(dead_code)]
pub fn is_valid_address(addr: &str) -> bool {
    addr.len() == 42 && addr.starts_with("0x")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_u256_conversion() {
        let value = U256::from(1_000_000_000_000_000_000_u128); // 1 ETH in wei
        let result = u256_to_f64(value, 18);
        assert_eq!(result, 1.0);
    }

    #[test]
    fn test_f64_conversion() {
        let value = 1.5;
        let result = f64_to_u256(value, 18);
        assert_eq!(result, U256::from(1_500_000_000_000_000_000_u128));
    }

    #[test]
    fn test_percentage_change() {
        let change = percentage_change(100.0, 110.0);
        assert_eq!(change, 10.0);
    }
}
