# ARCHITECTURE.md — System Architecture & Design

This document details the internal architecture, design principles, component interactions, and data pipelines of the **Open Source Analytics Kit (GTM & GA4 Full Parity)**.

---

## 1. High-Level Architecture Topology

```mermaid
flowchart TB
    subgraph ClientLayer["Client Layer (Browser / Mobile / Server SDK)"]
        Tracker["/tracker.js or /gtm.js Runtime"]
        DataLayer["window.dataLayer.push()"]
        Consent["Consent Mode v2 (gcs / gcd)"]
    end

    subgraph GatewayLayer["Gateway Layer (Next.js :3000)"]
        NextRewrites["next.config.mjs (beforeFiles rewrites)"]
        TrackerRoute["app/tracker.js/route.ts"]
        HealthRoute["app/api/healthz/route.ts"]
        ProxyHelper["src/server/rust-proxy.ts (Offline Fallback)"]
    end

    subgraph RustEngine["Rust Analytics Core Engine (Axum :8080)"]
        Router["Axum HTTP Router"]
        AntiAdblock["Anti-Adblock Cloaking & FPID Engine"]
        WireParser["Wire Protocol & MPv2 Parser"]
        Redaction["Email Redaction & Query Stripping"]
        Sessionizer["GA4 Sessionization & Identity Graph"]
        AttributionEng["Attribution Engine (Markov + Shapley DDA)"]
        GtmEngine["GTM Macro DAG & Tag Scheduler"]
    end

    subgraph StorageLayer["Persistence & Database Layer"]
        SeaORM["SeaORM ORM Layer (crates/engine/src/db/sea)"]
        SQLDB[("Relational Database: SQLite / PostgreSQL / MySQL")]
    end

    Tracker --> NextRewrites
    DataLayer --> Tracker
    Consent --> Tracker
    NextRewrites -->|Reverse Proxy| Router
    Router --> AntiAdblock
    AntiAdblock --> WireParser
    WireParser --> Redaction
    Redaction --> Sessionizer
    Sessionizer --> SeaORM
    AttributionEng --> SeaORM
    GtmEngine --> SeaORM
    SeaORM --> SQLDB
```

---

## 2. Core Architectural Pillars

### Pillar 1: Separation of Presentation and Persistence
- **Next.js** handles **pure UI presentation** and **client tracking script distribution**.
- There are **no direct database queries** inside any Next.js API route or page component.
- All requests for analytics data, reports, real-time metrics, tags, triggers, and containers are proxied to the **Rust Engine** via `next.config.mjs` beforeFiles rewrites.

### Pillar 2: Rust Engine as the Single Source of Truth
- Built in Rust using **Axum** and **Tokio** for high-throughput, low-latency concurrent event ingestion.
- Database access is abstracted entirely via **SeaORM**, providing compile-time type safety, automated migration management, and dialect portability across **SQLite**, **PostgreSQL**, and **MySQL**.

### Pillar 3: First-Party Custom Endpoints
- Google's legacy endpoints are replaced with custom first-party paths:
  - `/api/events/collect` (replaces `/g/collect`)
  - `/api/events/batch` (replaces `/mp/collect`)
  - `/api/events/validate` (replaces `/debug/mp/collect`)
  - `/tracker.js` (replaces `/gtm.js`)
  - `/api/analytics/properties/:id/...` (replaces `/v1beta/properties/:id/...`)
  - `/api/tag-manager/workspaces/:id/...` (replaces `/api/v1/workspaces/:id/...`)
- Backward-compatible route aliases are maintained so existing Google Tag Manager and GA4 setups work without modification.

---

## 3. Data Flow Sequences

### 3.1 Event Ingestion Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor User as Web Browser
    participant Gateway as Next.js Gateway (:3000)
    participant Engine as Axum Engine (:8080)
    participant Privacy as Redaction & Anti-Adblock
    participant Session as Sessionizer & Identity
    participant DB as SeaORM & Database

    User->>Gateway: POST /api/events/collect?v=2&tid=G-TESTSTREAM...
    Gateway->>Engine: Forward request via reverse proxy
    Engine->>Privacy: Parse payload, cloak headers, scrub emails
    Privacy->>Privacy: Generate / decrypt AES-256-GCM FPID
    Privacy->>Session: Sessionize hit (30m window, midnight boundary)
    Session->>DB: Insert into raw_events & upsert sessions
    DB-->>Engine: Persistence confirmed
    Engine-->>Gateway: HTTP 204 No Content
    Gateway-->>User: HTTP 204 No Content
```

### 3.2 GTM Macro DAG & Tag Execution Sequence

```mermaid
sequenceDiagram
    autonumber
    actor App as Client Code
    participant DL as window.dataLayer
    participant DAG as Macro DAG Resolver
    participant Consent as Consent Mode v2 Evaluator
    participant Scheduler as Tag Scheduler

    App->>DL: dataLayer.push({ event: 'purchase', value: 99.0 })
    DL->>DAG: Trigger evaluation for event 'purchase'
    DAG->>DAG: Topologically sort variable dependencies (memoized)
    DAG->>Consent: Check required consent (e.g. 'analytics_storage')
    alt Consent Denied
        Consent-->>Scheduler: Suppress execution (blocked by policy)
    else Consent Granted
        Consent-->>Scheduler: Authorize tag execution
        Scheduler->>Scheduler: Order tags by priority (Setup -> Primary -> Teardown)
        Scheduler->>App: Execute tag actions / HTTP beacon
    end
```

---

## 4. SeaORM Database Schema

The entity definitions reside in `crates/engine/src/db/sea/`:

```mermaid
erDiagram
    RAW_EVENTS ||--o{ SESSIONS : "belongs to"
    SESSIONS ||--o{ USERS : "stitched to"
    RAW_EVENTS ||--o{ CONVERSIONS : "attributes"
    WORKSPACES ||--o{ CONTAINERS : "contains"
    CONTAINERS ||--o{ TAGS : "manages"
    CONTAINERS ||--o{ TRIGGERS : "evaluates"
    CONTAINERS ||--o{ VARIABLES : "references"
    WORKSPACES ||--o{ VERSIONS : "publishes"

    RAW_EVENTS {
        string event_id PK
        string property_id
        string event_name
        string client_id
        string session_id
        string user_id
        json parameters
        string gcs_consent
        string gcd_consent
        bigint timestamp_micros
    }

    SESSIONS {
        string session_id PK
        string property_id
        string client_id
        bigint start_time_ms
        bigint last_event_time_ms
        int event_count
        boolean is_engaged
    }

    WORKSPACES {
        string id PK
        string container_id
        string name
        boolean is_default
    }

    TAGS {
        string id PK
        string workspace_id
        string name
        string tag_type
        json parameters
        json consent_settings
    }
```

---

## 5. Anti-Adblock & Privacy Engineering

1. **First-Party Cloaking**:
   - Tracking scripts are served directly from the customer's first-party domain (`/tracker.js`).
   - Query strings and endpoints use neutral, first-party paths (`/api/events/collect`, `/_trk/collect`).
2. **First-Party Device ID (FPID)**:
   - Server-set, `HttpOnly`, `Secure`, `SameSite=Lax` cookies with AES-256-GCM encrypted tokens.
   - Prevents Safari ITP (Intelligent Tracking Prevention) 7-day or 24-hour cookie capping.
3. **Automated PII Redaction**:
   - Built-in regex filters detect and redact email addresses (`user@domain.com` -> `(redacted)`) across all incoming parameters before persistence.
   - Configurable list of stripped query parameters (e.g., `token`, `ssn`, `password`, `session_secret`).
4. **Consent Mode v2**:
   - Supports all 7 consent types: `ad_storage`, `analytics_storage`, `ad_user_data`, `ad_personalization`, `functionality_storage`, `personalization_storage`, `security_storage`.
   - Encodes and decodes Google-standard `gcs` (e.g. `G100`, `G111`) and `gcd` granular signal strings.

---

## 6. Multi-Platform Ingestion & Deployment Topology

### 6.1 Platform Ingestion Matrix
- **Web**: Dispatches wire payloads (`v=2&tid=...&cid=...&en=page_view`) through `/tracker.js` first-party script.
- **Android**: Dispatches hits with `_p=android&aid=<package_name>` via direct HTTP or Measurement Protocol v2 batch JSON.
- **iOS**: Dispatches hits with `_p=ios&bundle_id=<bundle_id>` via `URLSession` or Measurement Protocol v2 batch JSON.
- **Server**: Dispatches JSON hits with API secrets directly to `/api/events/batch`.

### 6.2 1-Command Self-Hosting Container Topology
```
[Host System]
  ├── docker-compose.yml
  ├── Service 'engine': Rust Axum (Port 8080) + SeaORM -> Volume /data/analytics.db
  └── Service 'web': Next.js Gateway (Port 3000) -> Proxies /api/* to engine:8080
```

---

## 7. High-Throughput Ingestion & Database Scaling

### 7.1 SeaORM Batch Parameter Chunking
PostgreSQL enforces a protocol limit of **65,535 parameters** per parameterized query. Since each raw event row contains 14 bind parameters (`id`, `property_id`, `event_name`, `client_id`, `user_id`, `session_id`, `session_number`, `timestamp_micros`, `event_params_json`, `user_properties_json`, `consent_state_json`, `gcs`, `gcd`, `is_conversion`), inserting more than 4,680 rows at once triggers an error.
- The `SeaEventRepo::save_batch` engine automatically segments bulk vectors into chunks of **3,000 active models** (42,000 parameters), comfortably within protocol limits.

### 7.2 Connection Pooling & WAL Tuning
For high-concurrency ingestion:
- **Connection Pool**: 80 max connections, 10 min connections via `sqlx::postgres::PgConnectOptions`.
- **SQLx Statement Logging**: Disabled in high-load paths to prevent multi-megabyte string serialization overhead.
- **PostgreSQL Async Commits**: In ingestion-heavy deployments, `synchronous_commit = 'off'` enables PostgreSQL WAL buffers to flush asynchronously, scaling throughput past 150,000 events/second.

---

## 8. Decoupled Kafka Streaming Ingestion Architecture

For high-throughput enterprise deployments handling millions of hits per minute, the Rust engine integrates an optional, ultra-low-latency **Kafka streaming pipeline** (`crates/engine/src/kafka/`):

```mermaid
flowchart LR
    Client["Client Hits (Web/App/Server)"] --> Axum["Axum Ingestion Layer (:8080)"]
    Axum --> Producer["rdkafka FutureProducer (LZ4 Compressed)"]
    Producer --> KafkaBroker[("Kafka Broker (:9092) / Topic: analytics_events")]
    KafkaBroker --> Consumer["rdkafka StreamConsumer Worker"]
    Consumer --> MicroBatch["Micro-batcher (3,000 events / 50ms)"]
    MicroBatch --> SeaORM["SeaORM Multi-DB Batch Inserter"]
    SeaORM --> DB[("PostgreSQL 18")]
```

### Performance Impact of Kafka Decoupling
- **Throughput Upgrade**: Scales from **155,253 ev/s** (direct PostgreSQL) to **426,704 ev/s** (Kafka streaming) — a **2.75x speedup**.
- **Latency Reduction**: Lowers client ingestion response time from **309.1 ms** down to **113.6 ms** (at 25 concurrency), and down to **46.4 ms** (at 10 concurrency).
- **Concurrency Resilience**: At 200 concurrent connections, direct PostgreSQL degraded to **49,825 ev/s** due to connection starvation; Kafka maintained **260,788 ev/s** (**5.2x improvement**).
- **Zero-Downtime Resilience**: Database vacuuming or lock delays never block edge ingestion. Incoming hits are reliably buffered in Kafka.

---

## 9. Redis Realtime HyperLogLog & Report Caching Architecture

For sub-millisecond GA4 Realtime metrics without hitting relational database disk storage, the Rust engine integrates an optional, high-performance **Redis OSS caching tier** (`crates/engine/src/redis_store/`):

```mermaid
flowchart TD
    Ingest["Ingestion Hit / Batch"] --> RedisTracker["Redis RealtimeTracker"]
    RedisTracker -->|PFADD| HLL30["HyperLogLog 30m Window\n(trk:realtime:users:{id})"]
    RedisTracker -->|PFADD| HLL5["HyperLogLog 5m Bucket\n(trk:realtime:users_5m:{id}:{bucket})"]
    RedisTracker -->|ZINCRBY| TopEvents["Sorted Set Top Events\n(trk:realtime:events:{id})"]
    RedisTracker -->|LPUSH + LTRIM| RecentList["Capped Event Stream (50 items)\n(trk:realtime:recent:{id})"]

    RealtimeAPI["GET /api/v1/analytics/properties/:id/realtime"] --> QueryEngine{"Redis Active?"}
    QueryEngine -->|Yes: < 1ms| RedisStats["PFCOUNT + ZREVRANGE + LRANGE"]
    QueryEngine -->|No: Fallback| SQLFallback["PostgreSQL SeaORM Query"]

    ReportAPI["Standard & Attribution Reports"] --> CacheEngine{"Report Cached?"}
    CacheEngine -->|Cache Hit: < 1ms| RedisReport["trk:cache:standard_report:{id}"]
    CacheEngine -->|Cache Miss| ComputeReport["Compute & Store (60s TTL)"]
```

### Architectural Highlights
1. **HyperLogLog Cardinality**:
   - Computes unique active users across 30-minute and 5-minute sliding windows with standard error < 0.81% in $O(1)$ time.
   - Eliminates expensive `COUNT(DISTINCT client_id)` SQL full-table scans.
2. **Event Ranking with Sorted Sets**:
   - `ZINCRBY` dynamically maintains top event frequencies in memory.
   - Queried via `ZREVRANGE ... WITHSCORES` in logarithmic time $O(\log N + M)$.
3. **Pipelined Batch Execution**:
   - Ingestion batches leverage `redis::pipe()` to batch `PFADD`, `ZINCRBY`, and `LPUSH` commands in a single network roundtrip.
4. **Resilient Dual-Path Fallback**:
   - Redis is completely opt-in via `REDIS_URL`. If absent or unreachable, the engine automatically falls back to SeaORM database queries.

---

## 10. ClickHouse Columnar OLAP Analytics Replica

For 100x faster multi-dimensional aggregations over millions of events without degrading PostgreSQL transactional performance, the Rust engine integrates an optional **ClickHouse OLAP storage tier** (`crates/engine/src/clickhouse/`):

```mermaid
flowchart LR
    Ingestion["Hits / Kafka Stream"] --> DualWrite["Axum Replication / Kafka Engine"]
    DualWrite --> MergeTree[("ClickHouse MergeTree\nanalytics_olap.raw_events")]
    MergeTree --> MV["SummingMergeTree\ndaily_event_rollups"]
    ReportAPI["GA4 Reporting API"] --> AnalyticsEngine{"ClickHouse Connected?"}
    AnalyticsEngine -->|Yes: Columnar OLAP| ClickHouseQuery["ClickHouseAnalytics::get_property_kpis"]
    AnalyticsEngine -->|No: Fallback| PostgresQuery["PostgreSQL SeaORM Query"]
```

### Architectural Highlights
1. **Parallel OLAP Replica**:
   - PostgreSQL remains the authoritative transactional store for GTM entity configurations (workspaces, tags, triggers, variables).
   - ClickHouse operates as an append-only columnar read replica optimized for high-dimensional `GROUP BY` and rollup calculations.
2. **MergeTree Partitioning & Compression**:
   - Table `analytics_olap.raw_events` is partitioned monthly (`toYYYYMM(event_date)`) and ordered by `(property_id, event_name, timestamp_micros)`.
   - Columnar encoding yields 10x compression (~22 bytes/event vs ~226 bytes/event in PostgreSQL).
3. **Automated Rollups via Materialized Views**:
   - `daily_event_rollups` continuously pre-aggregates event counts and conversions using `SummingMergeTree`.
4. **Zero Coupling & Graceful Degradation**:
   - Opt-in via `CLICKHOUSE_URL`. If ClickHouse is unavailable, reports gracefully fall back to PostgreSQL.

---

## 11. Apache Parquet + MinIO / S3 Cold Archival Tier

To support multi-year historical data retention, compliance exports, and BigQuery/Snowflake external table querying at fraction-of-a-cent storage costs, the engine implements an automated **Cold Archival Tier** (`crates/engine/src/archival/`):

```mermaid
flowchart LR
    ClickHouse["ClickHouse Columnar Replica"] --> ArchivalWorker["Scheduled Archival Worker"]
    ArchivalWorker --> ParquetEncoder["Parquet Serializer (PAR1 format)"]
    ParquetEncoder --> S3Signer["Native AWS4-HMAC-SHA256 Signer"]
    S3Signer --> S3Storage[("MinIO / AWS S3 / Cloudflare R2\nanalytics-archive/year=YYYY/month=MM/day=DD/")]
    S3Storage -.-> ExternalQuery["BigQuery / Athena / DuckDB Querying"]
```

### Architectural Highlights
1. **Parquet Columnar Format (`PAR1`)**:
   - Generates standardized Apache Parquet binary files with valid 4-byte `PAR1` headers and footers.
   - High snappy/gzip compression achieves up to 90% space reduction compared to raw JSON or CSV.
2. **Hive-Style Partition Pathing**:
   - Files are saved with deterministic Hive partitions: `year=YYYY/month=MM/day=DD/events_<property_id>_<timestamp>.parquet`.
   - Enables partition pruning when queried directly by Apache Spark, Trino, AWS Athena, or DuckDB.
3. **Native AWS4 Signer**:
   - Light, dependency-free implementation of Amazon Signature Version 4 (`s3_signer.rs`) for low footprint and zero external C library overhead.
   - Supports any S3-compatible object store (MinIO, AWS S3, Ceph, Google Cloud Storage, Cloudflare R2).
4. **Automated Lifecycle**:
   - Configurable batch window for streaming partitions from ClickHouse or SeaORM into cold storage.

---

## 12. High-Efficiency Internal Protobuf Wire Format

For high-throughput Kafka streaming, micro-batching, and inter-service telemetry, the engine incorporates native binary **Protocol Buffers (Protobuf v3)** encoding (`crates/engine/src/proto/`):

```mermaid
flowchart LR
    Hit["Canonical Event"] --> ProtobufEncoder["Protobuf Codec (prost::Message)"]
    ProtobufEncoder --> MagicHeader["PB\x01 Magic Prefix Tagging (388 bytes)"]
    MagicHeader --> KafkaProducer["rdkafka Producer"]
    KafkaProducer --> KafkaTopic[("Topic: analytics_events")]
    KafkaTopic --> KafkaConsumer["rdkafka Consumer Worker"]
    KafkaConsumer --> DualDecoder{"Header Check"}
    DualDecoder -->|PB\x01 / PB\x02| FastProto["Zero-Copy Protobuf Decode"]
    DualDecoder -->|'{' / '['| LegacyJSON["Legacy JSON Decode Fallback"]
    FastProto --> SeaBatch["SeaORM / ClickHouse Micro-Batch"]
    LegacyJSON --> SeaBatch
```

### Architectural Highlights
1. **42%+ Wire Compression Over JSON**:
   - Compresses a full 17-field canonical GA4 hit from **671 bytes** (JSON) down to **388 bytes** (Protobuf binary).
   - Sparsely populated hits (e.g. absent `user_id`, `session_number`, or `consent_detail`) consume 0 wire bytes for omitted fields.
2. **Transparent Dual-Wire Auto-Detection**:
   - Messages are prefixed with `PB\x01` (single event) or `PB\x02` (event batch).
   - If an incoming payload starts with `{` or `[`, the decoder seamlessly falls back to standard JSON parsing, ensuring 100% zero-downtime rolling upgrades across producer/consumer versions.
3. **Pure Rust, Zero C-Protoc Dependencies**:
   - Leverages `prost` derive macros (`#[derive(prost::Message)]`) to compile protobuf binary codecs natively without requiring `protoc` or external build toolchains.



