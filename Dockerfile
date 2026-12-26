FROM rust:1-alpine AS builder

RUN apk add --no-cache musl-dev
WORKDIR /source
COPY . .
RUN cargo build --release --locked --manifest-path crates/cli/Cargo.toml

FROM alpine:3

RUN apk add --no-cache git
COPY --from=builder /source/crates/cli/target/release/agentic-discipline /source/crates/cli/target/release/agentic /usr/local/bin/

WORKDIR /workspace
ENTRYPOINT ["agentic-discipline"]
CMD ["doctor"]
