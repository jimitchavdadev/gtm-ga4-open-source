# DEVELOPMENT.md — Developer Workflow & Coding Standards

This guide covers setup instructions, architecture standards, coding invariants, and testing practices for developers contributing to the **Open Source Analytics Kit**.

---

## 1. Prerequisites & Toolchain

Ensure the following tools are installed on your machine:

- **Bun**: v1.4.0+ ([https://bun.sh](https://bun.sh))
- **Rust Toolchain**: 1.80+ ([https://rustup.rs](https://rustup.rs))
- **Git**: 2.30+
- (Optional) **SQLite CLI**, **PostgreSQL**, or **MySQL** for direct database inspection.

---

## 2. Strict Coding Invariants

Every pull request and commit must strictly adhere to these 5 invariants:

### Invariant 1: Modularity & File Length Limit (< 200 Lines)
- **Every single `.ts`, `.tsx`, `.rs`, and `.js` file must be under 200 lines.**
- Avoid monolithic components or giant utility files.
- If a file approaches ~180 lines, break it down:
  - Extract subcomponents into a dedicated subfolder (e.g. `components/onboarding/`).
  - Extract helper calculation functions into pure utilities.
  - Extract TypeScript interfaces and types into a shared `types.ts` or local type file.
- Verify file lengths before committing:
  ```bash
  find src app components hooks tests crates/engine/src -type f \( -name "*.ts" -o -name "*.tsx" -o -name "*.rs" \) -exec wc -l {} + | sort -n
  ```

### Invariant 2: Backend Source of Truth & Zero DB in Next.js
- **Next.js is strictly for frontend presentation and client tracker script serving.**
- Never import database drivers (`bun:sqlite`, `pg`, `mysql2`, Drizzle, etc.) inside `app/` routes or pages.
- All database schemas, relations, migrations, queries, mutations, and analytics processing belong exclusively in `crates/engine` using **SeaORM**.

### Invariant 3: SeaORM Everywhere in Rust
- All database operations in Rust must use **SeaORM** entities and query builders.
- Raw SQL queries must not be used unless performing vendor-specific dialect initialization.
- Models and relations are defined in `crates/engine/src/db/sea/`.

### Invariant 4: Quality Gates (Zero Errors & Warnings)
- All test suites must pass 100%:
  - `cargo test --manifest-path crates/engine/Cargo.toml` (Rust test suite)
  - `bun test` (TypeScript test suite)
- Zero linter warnings: `bun run lint`
- Zero typecheck errors: `bun run typecheck`

### Invariant 5: Git Branch Strategy
- **`main`**: Protected production branch. Never commit or push directly to `main`.
- **`staging`**: Primary integration branch for merged features.
- **`feat/*`** or **`fix/*`**: Work on dedicated feature branches branched from `staging`.

### Invariant 6: Continuous Documentation Synchronization
- **MANDATORY**: Always update the repository's `.md` documentation files (`AGENTS.md`, `ARCHITECTURE.md`, `ONBOARDING.md`, `DEVELOPMENT.md`, `README.md`) constantly based on progress made.
- Documentation is treated with the same discipline as code. Whenever endpoints, models, onboarding flows, or scripts change, update the corresponding documentation immediately.

---

## 3. Working with the Rust Engine (`crates/engine`)

### Running the Engine
```bash
cargo run --manifest-path crates/engine/Cargo.toml
```
The server listens on `http://localhost:8080` (or `PORT` environment variable).

### Adding a New SeaORM Entity
1. Define the entity model in `crates/engine/src/db/sea/<entity_name>.rs`:
   ```rust
   use sea_orm::entity::prelude::*;

   #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
   #[sea_orm(table_name = "example_entity")]
   pub struct Model {
       #[sea_orm(primary_key, auto_increment = false)]
       pub id: String,
       pub name: String,
       pub created_at: i64,
   }

   #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
   pub enum Relation {}

   impl ActiveModelBehavior for ActiveModel {}
   ```
2. Re-export the module in `crates/engine/src/db/sea/mod.rs`.
3. Add the table bootstrap schema to `crates/engine/src/db/sea_db.rs`.

### Running Backend Tests
```bash
cargo test --manifest-path crates/engine/Cargo.toml
```

---

## 4. Working with Next.js & Frontend

### Running the Dev Server
```bash
bun run dev
```
The frontend listens on `http://localhost:3000`.

### Custom Endpoints & Reverse Proxy
`next.config.mjs` proxies all first-party API calls directly to the Rust engine:
- `/api/events/:path*` -> `${rustEngineUrl}/api/v1/events/:path*`
- `/api/analytics/:path*` -> `${rustEngineUrl}/api/v1/analytics/:path*`
- `/api/tag-manager/:path*` -> `${rustEngineUrl}/api/v1/tag-manager/:path*`
- `/api/admin/:path*` -> `${rustEngineUrl}/api/v1/admin/:path*`

### Offline Unit Testing Fallback
When running unit tests without a live Rust server, `src/server/rust-proxy.ts` automatically uses `src/server/offline-fallback.ts` to return mock responses, ensuring CI test suites remain lightning-fast and self-contained.

---

## 5. Pre-Commit Checklist

Run this composite command before creating any pull request:

```bash
bun test && bun run lint && bun run typecheck && cargo test --manifest-path crates/engine/Cargo.toml
```

---

## 6. High-Throughput Smoke Testing & Concurrency Benchmarking

The repository includes high-performance benchmarking tools for PostgreSQL / SeaORM:

```bash
# 1. Concurrency Saturation Probe (tests concurrency levels 10 to 200)
bun run scripts/probe_concurrency.ts

# 2. Full-Throttle 10 Million Events Smoke Test
bun run scripts/smoke_test_10m.ts --events=10000000 --batch=5000 --concurrency=50

# 3. Clean Database After Tests
PGPASSWORD="analytics_pass" psql -h 127.0.0.1 -U jimitchavda -d analytics_db -c "TRUNCATE TABLE raw_events; VACUUM ANALYZE;"
```

### Measured Production Throughput
- **Direct PostgreSQL Saturation Peak**: **155,253 events/sec** at 25 concurrent workers.
- **Decoupled Kafka Streaming Peak**: **426,704 events/sec** at 25 concurrent workers (**2.75x throughput improvement**).
- **High Concurrency Resilience (200 workers)**: **260,788 events/sec** with Kafka vs 49,825 events/sec direct PostgreSQL (**5.2x speedup** under DB pool contention).
- **Full 10M Direct Ingestion**: **10,000,000 events** persisted to PostgreSQL in **196.38 seconds** (~3.27 minutes) at an average sustained rate of **50,923 events/sec**.
- **PostgreSQL Storage Footprint**: **2.26 GB** on disk for 10 million events with primary key indexes.
- **Redis Realtime & Caching**: HyperLogLog sub-millisecond active users and 60-second TTL standard report cache via `REDIS_URL=redis://127.0.0.1:6379`. Opt-in Docker Compose profile: `docker compose --profile redis up -d`.
- **ClickHouse OLAP Replica**: Columnar MergeTree storage with 10x compression (~22 bytes/event) and 100x faster analytical aggregations via `CLICKHOUSE_URL=http://127.0.0.1:8123`. Opt-in Docker Compose profile: `docker compose --profile olap up -d`.
