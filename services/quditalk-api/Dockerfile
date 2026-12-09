FROM rust:1.97-bookworm AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY src ./src
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/quditalk-api /usr/local/bin/quditalk-api
ENV QUDITALK_BIND=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["quditalk-api"]
