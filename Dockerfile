# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS builder
WORKDIR /src
COPY . .
RUN cargo build --release --bin ferrite-server --bin ferrite-convert

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 10001 -s /usr/sbin/nologin ferrite
WORKDIR /data
COPY --from=builder /src/target/release/ferrite-server /usr/local/bin/ferrite-server
COPY --from=builder /src/target/release/ferrite-convert /usr/local/bin/ferrite-convert
RUN chown -R ferrite:ferrite /data
USER ferrite
EXPOSE 25565/tcp 25575/tcp 9100/tcp
VOLUME ["/data"]
STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/local/bin/ferrite-server"]
CMD ["--headless", "--storage", "fworld", "--lighting-pool"]
