ARG PHP_VERSION=8.5
ARG TS=cli

FROM rust:latest AS rust

FROM php:${PHP_VERSION}-${TS}

RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential clang libclang-dev \
    && rm -rf /var/lib/apt/lists/*

COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup
ENV CARGO_HOME=/usr/local/cargo
ENV PATH="/usr/local/cargo/bin:${PATH}"

WORKDIR /workspace

ENTRYPOINT ["cargo"]
