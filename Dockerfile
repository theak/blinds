# ---- builder: static musl binary (rust:alpine targets musl by default) ----
FROM rust:1-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY static ./static
COPY windows.example.json ./
RUN cargo build --release --locked

# ---- runtime: nothing but the binary (the web app is baked into it) ----
FROM scratch
COPY --from=builder /app/target/release/blinds /blinds
ENV PORT=42790
EXPOSE 42790
HEALTHCHECK --interval=5m --timeout=10s --start-period=30s --retries=3 CMD ["/blinds", "healthcheck"]
ENTRYPOINT ["/blinds"]
