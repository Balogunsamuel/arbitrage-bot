use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::time::sleep;

/// Token bucket rate limiter for controlling RPC request rates
#[derive(Clone)]
pub struct RateLimiter {
    semaphore: Arc<Semaphore>,
    tokens_per_second: u32,
    last_refill: Arc<tokio::sync::Mutex<Instant>>,
}

impl RateLimiter {
    /// Create a new rate limiter
    ///
    /// # Arguments
    /// * `max_requests_per_second` - Maximum number of requests allowed per second
    pub fn new(max_requests_per_second: u32) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(max_requests_per_second as usize)),
            tokens_per_second: max_requests_per_second,
            last_refill: Arc::new(tokio::sync::Mutex::new(Instant::now())),
        }
    }

    /// Acquire a token before making a request
    /// This will block if the rate limit has been exceeded
    pub async fn acquire(&self) {
        // Try to acquire a permit
        let _permit = self.semaphore.acquire().await.unwrap();

        // Refill tokens based on time elapsed
        let mut last_refill = self.last_refill.lock().await;
        let elapsed = last_refill.elapsed();

        if elapsed >= Duration::from_secs(1) {
            // Refill tokens
            let tokens_to_add = (elapsed.as_secs_f64() * self.tokens_per_second as f64) as usize;
            let available = self.semaphore.available_permits();
            let max_tokens = self.tokens_per_second as usize;

            if available < max_tokens {
                let to_add = tokens_to_add.min(max_tokens - available);
                self.semaphore.add_permits(to_add);
            }

            *last_refill = Instant::now();
        }

        // Hold permit for a short time to enforce rate
        drop(_permit);
    }

    /// Acquire with a specific delay between requests
    pub async fn acquire_with_delay(&self, delay_ms: u64) {
        self.acquire().await;
        if delay_ms > 0 {
            sleep(Duration::from_millis(delay_ms)).await;
        }
    }
}

/// Global rate limiter wrapper for different operation types
pub struct GlobalRateLimiter {
    pub rpc_limiter: RateLimiter,
    pub execution_limiter: RateLimiter,
    pub simulation_limiter: RateLimiter,
}

impl GlobalRateLimiter {
    /// Create a new global rate limiter with sensible defaults
    pub fn new() -> Self {
        Self {
            // Limit RPC calls to 10 per second (conservative for public nodes)
            rpc_limiter: RateLimiter::new(10),
            // Limit executions to 2 per second to avoid spamming the network
            execution_limiter: RateLimiter::new(2),
            // Limit simulations to 5 per second
            simulation_limiter: RateLimiter::new(5),
        }
    }

    /// Create with custom limits
    pub fn with_limits(rpc_limit: u32, execution_limit: u32, simulation_limit: u32) -> Self {
        Self {
            rpc_limiter: RateLimiter::new(rpc_limit),
            execution_limiter: RateLimiter::new(execution_limit),
            simulation_limiter: RateLimiter::new(simulation_limit),
        }
    }
}

impl Default for GlobalRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}
