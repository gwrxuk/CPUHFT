# Multi-stage build for Rust HFT: release optimizations, minimal runtime image.
# Aligns with plan: Docker/Kubernetes CI/CD, low-latency, performance-critical Rust.

# -----------------------------------------------------------------------------
# Stage 1: Builder (release build with LTO, single codegen unit)
# -----------------------------------------------------------------------------
FROM rust:1-bookworm AS builder

WORKDIR /app

# Install build deps if needed later (e.g. openssl, pkg-config for TLS)
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Cache dependencies: build a dummy binary first so dependency layer is cached
COPY Cargo.toml Cargo.lock* ./
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src

# Build real application (only this layer rebuilds when src/ changes)
COPY src ./src
RUN touch src/main.rs && cargo build --release

# -----------------------------------------------------------------------------
# Stage 2: Runtime (minimal image for deployment / Kubernetes)
# -----------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/cpu-hft /usr/local/bin/

# Non-root user for safer execution in cluster
RUN useradd -r -u 100 -s /usr/sbin/nologin app
USER app

ENTRYPOINT ["/usr/local/bin/cpu-hft"]
