# Stage 1: build frontend
FROM node:22-alpine AS frontend
WORKDIR /app/frontend
COPY frontend/package.json ./
RUN npm install
COPY frontend/ ./
RUN npm run build

# Stage 2: build backend
FROM rust:1.82 AS backend
WORKDIR /app
COPY Cargo.toml ./
COPY backend/ ./backend/
RUN cargo build --release

# Stage 3: runtime
FROM alpine:3.20
RUN apk add --no-cache libgcc
WORKDIR /app
COPY --from=backend /app/target/release/ferret-clean ./
COPY --from=frontend /app/frontend/build ./static
EXPOSE 3000
CMD ["./ferret-clean"]

