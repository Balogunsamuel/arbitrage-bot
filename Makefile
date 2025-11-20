# Makefile for MEV Arbitrage Bot

.PHONY: help build test clean install deploy setup run check stats

help:
	@echo "MEV Arbitrage Bot - Available Commands:"
	@echo ""
	@echo "  make install        - Install all dependencies"
	@echo "  make build          - Build Rust project (release mode)"
	@echo "  make test           - Run all tests (Rust + Solidity)"
	@echo "  make test-rust      - Run Rust tests only"
	@echo "  make test-sol       - Run Solidity tests only"
	@echo "  make deploy         - Deploy Solidity contract"
	@echo "  make setup          - Setup deployed contract"
	@echo "  make run            - Run bot in production mode"
	@echo "  make simulate       - Run bot in simulation mode"
	@echo "  make check          - Check configuration"
	@echo "  make stats          - Show statistics"
	@echo "  make clean          - Clean build artifacts"
	@echo "  make fmt            - Format code"
	@echo "  make clippy         - Run Rust linter"
	@echo ""

install:
	@echo "Installing Rust dependencies..."
	cargo build
	@echo "Installing Solidity dependencies..."
	forge install foundry-rs/forge-std --no-commit
	forge install OpenZeppelin/openzeppelin-contracts --no-commit
	@echo "Setup .env file..."
	@test -f .env || cp .env.example .env
	@test -f config.toml || cp config.example.toml config.toml
	@echo "Installation complete!"

build:
	@echo "Building Rust project (release mode)..."
	cargo build --release

test: test-rust test-sol

test-rust:
	@echo "Running Rust tests..."
	cargo test --verbose

test-sol:
	@echo "Running Solidity tests..."
	forge test -vvv

deploy:
	@echo "Deploying contract..."
	./scripts/deploy.sh

setup:
	@echo "Setting up contract..."
	@read -p "Enter contract address: " addr; \
	./scripts/setup_contract.sh $$addr

run:
	@echo "Running bot in production mode..."
	cargo run --release -- run

simulate:
	@echo "Running bot in simulation mode..."
	cargo run --release -- run --simulate

check:
	@echo "Checking configuration..."
	cargo run --release -- check

stats:
	@echo "Showing statistics..."
	cargo run --release -- stats

clean:
	@echo "Cleaning build artifacts..."
	cargo clean
	rm -rf out/
	rm -rf cache/
	rm -rf lib/

fmt:
	@echo "Formatting Rust code..."
	cargo fmt

clippy:
	@echo "Running Clippy..."
	cargo clippy -- -D warnings

redis-start:
	@echo "Starting Redis..."
	redis-server &

redis-stop:
	@echo "Stopping Redis..."
	redis-cli shutdown

logs:
	@tail -f logs/arbitrage.log

metrics:
	@echo "Opening metrics endpoint..."
	@echo "Visit: http://localhost:9090/metrics"

docker-build:
	@echo "Building Docker image..."
	docker build -t mev-arbitrage-bot .

docker-run:
	@echo "Running in Docker..."
	docker run --env-file .env -v $(PWD)/config.toml:/app/config.toml mev-arbitrage-bot
