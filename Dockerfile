# Multi-stage Dockerfile for MEV Arbitrage Bot

# Stage 1: Build Rust application
FROM rust:1.75-slim as rust-builder

WORKDIR /app

# Install build dependencies
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy Cargo files
COPY Cargo.toml ./

# Copy source code
COPY src ./src

# Build release binary
RUN cargo build --release

# Stage 2: Runtime
FROM debian:bookworm-slim

WORKDIR /app

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN useradd -m -u 1000 arbbot && \
    chown -R arbbot:arbbot /app

# Copy binary from builder
COPY --from=rust-builder /app/target/release/mev_arbitrage /app/

# Copy config example (user should mount their own)
COPY config.example.toml /app/

# Create logs directory
RUN mkdir -p /app/logs && chown -R arbbot:arbbot /app/logs

USER arbbot

# Expose metrics port
EXPOSE 9090

# Health check
HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD [ "sh", "-c", "test -f /app/mev_arbitrage" ]

# Default command
ENTRYPOINT ["/app/mev_arbitrage"]
CMD ["run"]
