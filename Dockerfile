FROM rust:1-bookworm AS builder
WORKDIR /work
COPY Cargo.toml Cargo.lock README.md LICENSE ./
COPY crates ./crates
COPY bindings ./bindings
RUN cargo build --locked --release -p unrender-cli

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && useradd -m -u 10001 agent
COPY --from=builder /work/target/release/unrender /usr/local/bin/unrender
USER agent
WORKDIR /home/agent
ENTRYPOINT ["unrender"]
CMD ["doctor"]
