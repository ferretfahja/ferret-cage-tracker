# Stage 1: build frontend
FROM node:22-alpine AS frontend
WORKDIR /app/frontend
RUN corepack enable
COPY frontend/package.json frontend/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY frontend/ ./
RUN pnpm build

# Stage 2: build backend
FROM rust:1.88 AS backend
WORKDIR /app
COPY backend/ ./backend/
RUN cargo build --release --locked --manifest-path backend/Cargo.toml

# Stage 3: runtime
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y libsqlite3-0 && rm -rf /var/lib/apt/lists/*
WORKDIR /app
RUN mkdir -p /app/data
COPY --from=backend /app/backend/target/release/ferret-clean ./
COPY --from=frontend /app/frontend/build ./static
EXPOSE 3000
CMD ["./ferret-clean"]
