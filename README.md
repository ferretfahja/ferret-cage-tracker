# 🐾 Ferret Cage Cleaning Tracker

A lightweight web app for Ferret Dreams Rescue and Adoption (https://ferretdreams.org): track bedding changes, water bowl refreshes, and food changes across every cage, with at-a-glance color coding so volunteers can see what's overdue before it becomes a problem.

Built to replace a paper clipboard sheet — same columns, same mental model, but shared live across every volunteer's phone.

**Live:** https://cage-tracker.spaceferret.dev

---

## Why

The rescue ran on a paper tracker: a clipboard with rows for each cage and columns for bedding, water, and food, each with a date. It worked, but it had the usual paper problems — only one person could see it at a time, nothing told you what was overdue, and the sheet had to be walked back to the office to be read.

This keeps the sheet's shape and adds the two things paper can't do: **color coding** that flags cages approaching or past their cleaning cycle, and **live updates** so everyone's screen reflects a clean the moment it's logged.

---

## Features

- **Three tracked tasks per cage** — bedding, water, food — each with its own last-done date and its own color
- **Per-task color coding** — green when fresh, yellow past 70% of the cycle, red when overdue. A cage can be green on bedding and red on water
- **Live updates** — WebSocket broadcast means every connected device refreshes when anyone logs a clean
- **Volunteer mode** — PIN-gated, initials remembered per device, confirm modal before logging to prevent fat-finger entries
- **Admin mode** — password-gated; add, edit, and delete cages, plus cycle-length metadata
- **Dark mode** — remembered per device
- **Mobile-first** — sticky location column, horizontally scrollable table, 44px touch targets

---

## Stack

| Layer | Choice |
| :--- | :--- |
| Backend | Rust, axum 0.7, sqlx (SQLite) |
| Frontend | SvelteKit 5 (runes), TypeScript, Vite |
| Realtime | axum WebSocket + tokio broadcast channel |
| Reverse proxy | Caddy 2 (automatic HTTPS via Let's Encrypt) |
| Packaging | Docker multi-stage build, Docker Compose |
| Hosting | AWS Lightsail |

The whole thing ships as one container: the Rust binary serves the API, the WebSocket, and the compiled Svelte static assets from a single port.

---

## Architecture

```
Browser (Svelte)
   │  HTTPS / WSS
   ▼
Caddy :443  ──reverse_proxy──▶  ferret-cage-tracker:3000
                                     │
                                     ├── /api/*  → axum handlers
                                     ├── /ws     → WebSocket broadcast
                                     └── /*      → static Svelte build
                                     │
                                     ▼
                               SQLite (ferret.db)
```

Two tables, no joins in the hot path:

```sql
cages  (id, location, cage_no, status, cycle_days)
cleans (id, cage_id, task_type, done_at, done_by)
```

Per-task last-done dates come from correlated subqueries over `cleans` filtered by `task_type` — one table, no extra schema.

---

## API

| Method | Path | Auth | Purpose |
| :--- | :--- | :--- | :--- |
| GET | `/api/cages` | — | List cages with per-task last-clean dates |
| POST | `/api/cages` | — | Create a cage |
| PUT | `/api/cages/:id` | — | Update a cage |
| DELETE | `/api/cages/:id` | — | Delete a cage |
| POST | `/api/cages/:id/clean` | — | Log a clean (`task_type`, `done_by`) |
| POST | `/api/admin/login` | — | Verify admin password |
| POST | `/api/pin/check` | — | Verify volunteer PIN |
| GET | `/ws` | — | WebSocket for live refresh |

> **Note:** auth is enforced in the UI, not on the API. The endpoints are open to direct calls. Fine for a trusted rescue network; worth adding a middleware if this ever faces the open internet with untrusted users.

---

## Running it

### With Docker Compose (production shape)

```yaml
services:
  ferret-cage-tracker:
    image: ferret-cage-tracker:latest
    restart: unless-stopped
    environment:
      ADMIN_PASSWORD: "change-me"
      VOLUNTEER_PIN: "0000"
      DATABASE_PATH: /app/data/ferret.db
    volumes:
      - ferret-data:/app/data
    networks:
      - ferret-net

  caddy:
    image: caddy:2
    restart: unless-stopped
    ports:
      - "80:80"
      - "443:443"
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro
      - caddy-data:/data
      - caddy-config:/config
    networks:
      - ferret-net
    depends_on:
      - ferret-cage-tracker

volumes:
  ferret-data:
  caddy-data:
  caddy-config:

networks:
  ferret-net:
```

`Caddyfile`:

```
cage-tracker.example.com {
    reverse_proxy ferret-cage-tracker:3000
}
```

```bash
docker compose up -d
```

### Local development

```bash
# backend
cd backend && cargo run

# frontend
cd frontend && pnpm install && pnpm dev
```

---

## Deploying

The image is built on a dev machine and shipped as a tarball:

```bash
docker build --no-cache -t ferret-cage-tracker .
docker save ferret-cage-tracker | gzip > ferret-cage-tracker.tar.gz
scp ferret-cage-tracker.tar.gz docker-compose.yml Caddyfile user@host:~

# on the server
docker load < ferret-cage-tracker.tar.gz
docker compose up -d
```

**Always verify before shipping.** A stale image riding the same tag is the easiest way to deploy nothing and think you deployed something:

```bash
docker run -d --rm --name test -p 18080:3000 -e DATABASE_PATH=/tmp/test.db ferret-cage-tracker
curl -s -o /dev/null -w "%{http_code}\n" -X POST http://localhost:18080/api/cages/1/clean \
  -H 'Content-Type: application/json' -d '{"task_type":"bedding","done_by":"test"}'
docker rm -f test
```

Expect `200`. Anything else, don't ship.

---

## Seeding

Populate cages, then mark everything done so the board starts green:

```bash
./seed.sh
```

The seed script logs bedding, water, and food as done **now** for every cage, so colors start fresh and the clock runs forward from that moment. First yellow at roughly 70% of the cycle, red at 100%.

---

## Gotchas

A few things that cost real debugging time, documented so they don't cost it twice:

- **axum 0.7 uses `:id`, not `{id}`.** The `{id}` syntax is axum 0.8. In 0.7 a `{id}` route is a literal path string that never matches `/api/cages/1`, so every param request falls through to the static file handler and returns `405 Method Not Allowed` with `allow: GET,HEAD`. That response is the signature of an unmatched route, not a missing handler.
- **Duplicate route registrations panic at boot.** Two `.route()` calls on the same path kill the process before it binds. The container exits immediately and curl reports `000`.
- **HTTPS to a raw IP will never work.** Certificates bind to hostnames. Use the domain; the IP is only useful for direct HTTP testing.
- **Caddy answers only matching `Host` headers.** Once Caddy owns port 80, requests to `localhost` or the bare IP get redirected or dropped unless a site block matches. Use `-H "Host: your.domain"` when testing locally.
- **Compose creates its own volumes.** A volume from an earlier `docker run -v` is not the same as the Compose-managed one, so a fresh `compose up` can look like data loss when it's just a different volume.

---

## Roadmap

- [ ] Per-cage history view (the `cleans` table already holds everything)
- [ ] Server-side auth middleware on write endpoints
- [ ] Idempotent seed script
- [ ] WebSocket reconnect loop on the client

---

## License

MIT

