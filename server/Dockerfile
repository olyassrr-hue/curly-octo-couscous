# Build from the repository root:
#   docker build -f server/Dockerfile -t relay-server .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY proto proto
COPY server server
WORKDIR /src/server
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home /data relay \
 && mkdir /data && chown relay /data
COPY --from=build /src/server/target/release/relay-server /usr/local/bin/relay-server
USER relay
ENV RELAY_DATA_DIR=/data \
    RELAY_BIND=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
CMD ["relay-server"]
