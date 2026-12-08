# Build:  docker build -f crates/hop-pub/Dockerfile -t hop-pub .
# Run:    docker run -d --name hop-pub -p 7777:7777/udp -v hop-pub:/data hop-pub
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p hop-pub --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home /data --uid 10001 hop
COPY --from=build /src/target/release/hop-pub /usr/local/bin/hop-pub
USER hop
VOLUME ["/data"]
EXPOSE 7777/udp
ENV HOP_PUB_DIR=/data HOP_PUB_LISTEN=0.0.0.0:7777 RUST_LOG=info,iroh=warn,noq=warn
ENTRYPOINT ["/usr/local/bin/hop-pub"]
