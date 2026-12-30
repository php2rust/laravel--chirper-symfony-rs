# syntax=docker/dockerfile:1
# A static binary (musl), then an empty image that holds only the program and its static files.
FROM rust:1.101.0-alpine@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997 AS build
RUN apk add --no-cache git musl-dev openssl-dev openssl-libs-static pkgconf
ENV OPENSSL_STATIC=1
# Records the dependency list in the binary, so that scanners such as Trivy can check it.
RUN cargo install cargo-auditable --locked --version 0.7.8
WORKDIR /app
COPY rust-toolchain.toml ./
RUN rustup toolchain install && cargo --version
COPY Cargo.toml Cargo.lock askama.toml build.rs schema.sql ./
COPY src src
COPY templates templates
COPY typed typed
RUN cargo auditable build --release --locked && mkdir /data

FROM scratch
COPY --from=build /app/target/release/chirper /app/chirper
COPY --from=build --chown=65532:65532 /data /data
COPY static /app/static
WORKDIR /app
USER 65532:65532
ENV BIND_ADDR=0.0.0.0:8080 DATABASE_PATH=/data/database.sqlite
EXPOSE 8080
ENTRYPOINT ["/app/chirper"]
