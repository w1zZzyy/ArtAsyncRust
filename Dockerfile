# Multi-stage build
FROM rust:1.71 AS builder
WORKDIR /usr/src/rust_art_analysis


# Копируем только манифесты сначала для ускорения кэширования
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src


# Скопируем исходники
COPY src ./src


# Собираем релиз
RUN cargo build --release


# Результирующий образ
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /usr/src/rust_art_analysis/target/release/rust_art_analysis /usr/local/bin/rust_art_analysis
EXPOSE 8090
CMD ["/usr/local/bin/rust_art_analysis"]