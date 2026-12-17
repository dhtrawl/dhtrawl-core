FROM rust:1.98-alpine3.24 AS build
RUN apk add --no-cache musl-dev gcc g++
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY benches ./benches
COPY tests ./tests
COPY migrations ./migrations
RUN cargo build --release --bin dhtrawl

FROM alpine:3.24
LABEL org.opencontainers.image.title="dhtrawl"
LABEL org.opencontainers.image.description="High-performance Rust DHT crawler and raw data core"
LABEL org.opencontainers.image.licenses="MIT"
RUN apk add --no-cache ca-certificates curl tzdata \
    && addgroup -g 1000 -S dhtrawl \
    && adduser -u 1000 -S -G dhtrawl -h /home/dhtrawl dhtrawl \
    && mkdir -p /home/dhtrawl/.config/dhtrawl /home/dhtrawl/.local/share/dhtrawl \
    && chown -R dhtrawl:dhtrawl /home/dhtrawl
ENV MALLOC_ARENA_MAX=2 \
    MALLOC_TRIM_THRESHOLD_=131072
COPY --from=build /src/target/release/dhtrawl /usr/bin/dhtrawl
EXPOSE 3333 3334/udp
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD ["curl", "-fsS", "http://127.0.0.1:3333/healthz"]
ENTRYPOINT ["dhtrawl"]
