# syntax=docker/dockerfile:1

# The web app is the same for every platform, so it is built once, without emulation.
FROM --platform=$BUILDPLATFORM node:26-slim AS web
RUN npm install --global pnpm@11.1.1
WORKDIR /src/web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web ./
COPY pictures /src/pictures
RUN pnpm build

FROM rust:1-slim-trixie AS server
ARG TARGETARCH
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY pictures pictures
COPY --from=web /src/web/dist web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=target-$TARGETARCH \
    cargo build --locked --release -p prince-inventory-server --features embed-web \
    && install -D target/release/prince-inventory /out/prince-inventory \
    && mkdir /out/data

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=server /out/prince-inventory /usr/local/bin/
COPY LICENSE THIRD-PARTY-LICENSES.txt /
# A new volume takes its owner from this directory.
COPY --from=server --chown=nonroot:nonroot /out/data /data
ENV SQLITE_TMPDIR=/data \
    PRINCE_INVENTORY_BIND=0.0.0.0:8080 \
    PRINCE_INVENTORY_DATABASE_URL=sqlite:///data/prince-inventory.db \
    PRINCE_INVENTORY_ATTACHMENTS_DIR=/data/attachments
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/prince-inventory"]
