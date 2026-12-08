# syntax=docker/dockerfile:1
# Hop pub container image (linux/amd64, linux/arm64, linux/arm/v7).
#
# Build from source (cross-compiles on the build machine with zig, so
# multi-arch builds don't need emulation):
#   docker build -f crates/hop-pub/Dockerfile -t hop-pub .
#   docker buildx build -f crates/hop-pub/Dockerfile \
#     --platform linux/amd64,linux/arm64,linux/arm/v7 -t hop-pub .
#
# Or package the binaries of a published release (checksums verified):
#   docker buildx build -f crates/hop-pub/Dockerfile --build-arg SOURCE=release \
#     --build-context release=/path/to/release-folder -t hop-pub .
#
# Run:
#   docker run -d --name hop-pub --restart unless-stopped \
#     -p 7777:7777/udp -v hop-pub:/data hop-pub
#   docker logs hop-pub | grep hop1.        # the invite code
ARG SOURCE=build

# ---- from source ---------------------------------------------------------
FROM --platform=$BUILDPLATFORM rust:1-slim-bookworm AS bins-build
ARG TARGETARCH
ARG TARGETVARIANT
# Pin zig with --build-arg ZIG_VERSION=0.15.1 (default: latest on PyPI).
ARG ZIG_VERSION=
RUN apt-get update && apt-get install -y --no-install-recommends python3-pip \
    && rm -rf /var/lib/apt/lists/* \
    && pip3 install --break-system-packages --no-cache-dir "ziglang${ZIG_VERSION:+==$ZIG_VERSION}" \
    && cargo install --locked cargo-zigbuild
WORKDIR /src
COPY . .
RUN set -eu; \
    case "${TARGETARCH}${TARGETVARIANT}" in \
      amd64) t=x86_64-unknown-linux-musl ;; \
      arm64) t=aarch64-unknown-linux-musl ;; \
      armv7|arm) t=armv7-unknown-linux-musleabihf ;; \
      *) echo "unsupported platform ${TARGETARCH}${TARGETVARIANT}" >&2; exit 1 ;; \
    esac; \
    rustup target add "$t"; \
    cargo zigbuild --release --locked -p hop-pub -p hop-cli --target "$t"; \
    mkdir -p /out; cp "target/$t/release/hop-pub" "target/$t/release/hop" /out/

# ---- from a release folder (--build-context release=DIR) -----------------
# Replaced by --build-context release=DIR.
FROM scratch AS release
FROM alpine:3 AS bins-release
ARG TARGETARCH
ARG TARGETVARIANT
COPY --from=release . /release/
RUN set -eu; cd /release; \
    case "${TARGETARCH}${TARGETVARIANT}" in \
      amd64) p=linux-x86_64 ;; arm64) p=linux-arm64 ;; armv7|arm) p=linux-armv7 ;; \
      *) echo "unsupported platform ${TARGETARCH}${TARGETVARIANT}" >&2; exit 1 ;; \
    esac; \
    f="$(ls hop-pub-*-$p.tar.gz | head -n 1)"; \
    grep "  $f\$" SHA256SUMS | sha256sum -c -; \
    mkdir -p /out /x; tar -xzf "$f" -C /x; \
    cp /x/*/hop-pub /x/*/hop /out/

FROM bins-${SOURCE} AS bins

# ---- runtime -------------------------------------------------------------
FROM alpine:3
RUN apk add --no-cache ca-certificates \
    && addgroup -S -g 10001 hop \
    && adduser -S -D -H -u 10001 -G hop -h /data hop \
    && mkdir -p /data && chown hop:hop /data && chmod 0700 /data
COPY --from=bins /out/hop-pub /out/hop /usr/local/bin/
USER hop
VOLUME ["/data"]
EXPOSE 7777/udp
ENV HOP_PUB_DIR=/data \
    HOP_PUB_LISTEN=0.0.0.0:7777 \
    RUST_LOG=info,iroh=warn,noq=warn \
    NO_COLOR=1
ENTRYPOINT ["/usr/local/bin/hop-pub"]
