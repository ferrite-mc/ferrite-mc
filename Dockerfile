# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS builder
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --bin ferrite-server \
    && mkdir -p /out \
    && cp target/release/ferrite-server /out/

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 10001 -s /usr/sbin/nologin ferrite
WORKDIR /data
COPY --from=builder /out/ferrite-server /usr/local/bin/ferrite-server
RUN chown -R ferrite:ferrite /data
USER ferrite
EXPOSE 25565/tcp 25575/tcp 9100/tcp
VOLUME ["/data"]
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/25565"]
ENTRYPOINT ["/usr/local/bin/ferrite-server"]
CMD ["--headless", "--storage", "fworld", "--lighting-pool"]
