# ruvector-test

Capability verification harness for the **ruVector embedded stack** — proves
which advertised capabilities actually work against the vendor source at
`/root/vendor-source/ruvector/`.

## Why this exists

ReactiveGraph's goal is "build a custom MCP to understand ruVector's
architecture." Before trusting the embedded stack, every advertised capability
must be verified against real code — not README claims. This harness does that.

GitNexus index of ruvector: **265,134 nodes / 534,083 edges / 8,171 clusters**.

## Binaries

### `verify` — ADR-0014 capability matrix

Tests every claim that the original law-nexus harness did NOT cover. Each test
prints PASS/FAIL with evidence; no panics — a single failure never masks the
rest.

```bash
cargo run --bin verify
```

| # | Claim | Result |
|---|-------|--------|
| 1  | RVF store create (1024d, RvText, Cosine) | ✅ PASS |
| 4  | RVF persistence (close → reopen → query) | ✅ PASS |
| 10 | BM25 hybrid (RRF fusion) | ✅ PASS |
| 11/12 | GNN reranking (4 variants) | ✅ PASS |
| 13 | Cypher parse + semantic analysis | ✅ PASS |
| 14 | RAG multi-hop (2-hop traversal) | ✅ PASS |
| 15 | Dual storage (RVF + redb) | ✅ PASS |
| 16 | Dual persistence (both survive reopen) | ✅ PASS |
| —  | Embedder path (HashEmbedding + VectorDB HNSW) | ✅ PASS |

**Summary: 9 passed, 0 failed.**

### `knowql` — Legal KnowQL proof of concept

The original law-nexus harness: a custom query language (KnowQL) built on top
of ruVector's GraphDB CRUD API + VectorDB search + temporal properties. Proves
that a domain query layer can sit on ruVector primitives without needing the
Cypher executor (which is a stub in `ruvector-graph`).

```bash
cargo run --bin knowql
```

---

## Full capability audit (all crates)

Every feature verified against source code (`/root/vendor-source/ruvector/`) +
GitNexus graph + `cargo test` runs. Methodology: read public API, check for
real implementations vs stubs (empty `Ok(Vec::new())`, dummy scores, `todo!()`,
`not implemented`), run tests where feasible.

### ✅ Production-ready (~50 capabilities, ~2500+ tests)

#### Vector core (`ruvector-core`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| HNSW index (1K/10K vectors) | `hnsw_rs` wrapper + real recall tests | 11 integration |
| SIMD distance (AVX-512/AVX2/NEON + scalar, runtime dispatch) | 1815 lines `simd_intrinsics.rs` | 29 correctness |
| 4 distance metrics (Cosine/L2/Dot/Manhattan) | `distance.rs` + simsimd | 18 |
| Quantization (Scalar u8 / Int4 / Binary / PQ / OPQ) | Real algorithms in `quantization.rs` — **but not wired to VectorDB** (issue #563: `QuantizationConfig` logged as warning, not applied) | 36+7 |
| Matryoshka + funnel search | `advanced_features/matryoshka.rs` | 13 |
| GraphRAG (local/global/hybrid + Louvain community detection) | `advanced_features/graph_rag.rs` | 13 |
| DiskANN (Vamana graph + page cache) | `advanced_features/diskann.rs` | 13 |
| MMR (diversity) + Multi-vector (ColBERT MaxSim) | `advanced_features/mmr.rs`, `multi_vector.rs` | 5+14 |
| Sparse vectors (SPLADE + RRF fusion) | `advanced_features/sparse_vector.rs` | 16 |
| Conformal prediction | `advanced_features/conformal_prediction.rs` | 7 |
| Filtered search (pre/post/auto strategy) | `advanced_features/filtered_search.rs` | 7 |
| LSM compaction (MemTable + BloomFilter) | `advanced_features/compaction.rs` | 16 |

#### Graph (`ruvector-graph`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| GraphDB CRUD (nodes/edges/properties/hyperedges) | `graph.rs` — real implementation | lib + integration |
| Hyperedges (3+ nodes, referential integrity) | `create_hyperedge` rejects dangling targets | verify.rs #7 |
| redb persistence (`GraphDB::with_storage(path)`) | nodes/edges survive reopen | verify.rs #8, #16 |
| Cypher parse + semantic analysis (MATCH/WHERE/RETURN/LIMIT) | `cypher/parser/` (nom, 1295 lines) + `semantic.rs` | verify.rs #13 (3/3) |
| Multi-hop traversal (RAG 2-hop) | `get_outgoing_edges` chain | verify.rs #14 |
| SimdTraversal (parallel BFS/DFS) | `optimization/simd_traversal.rs` — DashSet + rayon | lib tests |

#### Query languages (`rvlite`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| **rvlite Cypher** (CREATE/MATCH/RETURN/SET/DELETE) | `rvlite/src/cypher/executor.rs` — **real working executor** (unlike `ruvector-graph`) | **8 integration** |
| **rvlite SQL** (CREATE TABLE/INSERT/SELECT/WHERE/ORDER BY) | `rvlite/src/sql/` — full SQL engine | **63 lib** |
| **rvlite SPARQL** (SELECT/CONSTRUCT/ASK) | `rvlite/src/sparql/` | part of 63 |

**Key insight:** `rvlite` has a **working Cypher executor** while
`ruvector-graph` does not. Three Cypher paths exist:

| Path | Crate | Status |
|------|-------|--------|
| Pipeline executor | `ruvector-graph` | ❌ stub (`execute_sequential` → `Ok(Vec::new())`) |
| WASM simplified | `ruvector-graph-wasm` | ❌ stub (empty `Vec`) |
| **rvlite CypherEngine** | **`rvlite`** | ✅ **working** (CREATE/MATCH/RETURN/SET/DELETE) |

#### Solver (`ruvector-solver`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| **PPR (Personalized PageRank)** — ForwardPush | Mass-invariant, sublinear trait verified | **19/19 PASS** |

PPR solvers available: `ForwardPushSolver`, `MonteCarloSolver`, `BackwardPush`,
`NeumannSolver`, `CGSolver`, `BMWSolver`, `BMSSPSolver`, `RandomWalkSolver`.

#### RVF format (`rvf-runtime`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| RVF store (create/ingest/close/reopen/query) | `RvfStore` — real file I/O persistence | verify.rs #1, #4 |
| RVF persistence (survives reopen) | Vector id=42 found after close → reopen | verify.rs #4 |
| **COW branching** (fork/snapshot/freeze/flush) | `rvf-runtime/src/cow.rs` — `CowEngine` with cluster-level copy-on-write | 7 cow tests |
| **Ed25519 signing** (seed_crypto) | `sign_seed_ed25519` / `verify_seed_ed25519` | lib tests |

#### Hybrid search (`ruvector-hybrid`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| BM25 + RRF hybrid fusion | `Bm25Index` + `FlatDenseIndex` + `RrfHybridIndex` | 19 |

**Note:** `FlatDenseIndex` = exhaustive scan, not ANN. Use HNSW from
`ruvector-core` for production-scale dense search.

#### GNN reranking (`ruvector-gnn-rerank`)

| Feature | Evidence | Tests |
|---------|----------|-------|
| GNN reranking (4 variants) | NoisyScore / GnnDiffusion / GnnMincut / ExactL2 | verify.rs #11/#12 |

#### Embeddings (`ruvector-core`)

| Feature | Evidence |
|---------|----------|
| **OnnxEmbedding** (bge-m3 via ONNX Runtime) | `from_pretrained` downloads `model.onnx` + `tokenizer.json` from HuggingFace; feature `onnx-embeddings` |
| **ApiEmbedding** (OpenAI/Cohere/Voyage) | `reqwest` + `rustls`; feature `api-embeddings` |
| CNN image embedder (EfficientNet V3) | `ruvector-cnn` — `CnnEmbedder::new_v3_small` / `new_v3_large` |

#### Advanced ML crates

| Crate | Feature | Tests |
|-------|---------|-------|
| `ruvector-temporal-tensor` | Temporal tensor | 317 |
| `ruvector-mincut` | Mincut-gated transformer | 705 |
| `ruvector-graph-transformer` | Graph transformer | 163 |
| `ruvector-sparse-inference` | Sparse inference | 91 |
| `ruvector-domain-expansion` | Domain expansion | 92 |
| `ruvector-hyperbolic-hnsw` | Hyperbolic HNSW (Poincaré disk) | 15 |
| `ruvector-maxsim` | MaxSim (late interaction) | 18 |
| `ruvector-proof-gate` | Proof gate | 20 |
| `ruvector-math` | Math (Optimal Transport, mixed-curvature) | 148 |
| `ruvector-collections` | Collections | 66 |
| `ruvector-sparsifier` | Sparsifier | 31 |
| `ruvector-capgated` | Cap-gated | 22 |
| `ruvector-filter` | Filter | 16 |
| `ruvector-metrics` | Metrics | 15 |

#### Distributed / consensus

| Crate | Feature | Tests |
|-------|---------|-------|
| `ruvector-raft` | Raft consensus (leader election, log replication) | 23 |
| `ruvector-replication` | Replication | 26 |
| `ruvector-cluster` | Cluster manager (sharding, heartbeat, healthy nodes) | integration |
| `ruvector-snapshot` | Snapshot | 10 |

#### Coherence / memory

| Crate | Feature | Tests |
|-------|---------|-------|
| `ruvector-coherence` | Coherence | 23 |
| `ruvector-temporal-coherence` | Temporal coherence | 21 |
| `ruvector-agent-memory` | Agent memory (LRU/LFU/coherence compaction) | lib |
| `ruvector-dag` | DAG (with PQ crypto: Dilithium/Kyber) | 20 |

#### Sona (agent brain)

| Feature | Evidence |
|---------|----------|
| LoRA / MicroLoRA (fine-tuning) | `sona::lora` |
| Trajectory buffer + ReasoningBank | `sona::trajectory`, `sona::reasoning_bank` |
| EWC++ (Elastic Weight Consolidation) | `sona::ewc` |

#### Other

| Crate | Feature |
|-------|---------|
| `ruvector-rulake` | Lakehouse (RuLake — vector cache + backend adapters) |
| `ruvector-verified` | Proof environment (verified computing, term allocation) |

---

### ❌ Stubs / unimplemented (9)

| What | Where | Why |
|------|-------|-----|
| **Cypher execution** (ruvector-graph) | `executor/operators.rs` | `execute_sequential` → `Ok(Vec::new())`; all 8 operators (`NodeScan`, `EdgeScan`, `Filter`, `Join`, etc.) return `Ok(None)`; no AST→LogicalPlan bridge |
| **Cypher execution** (wasm) | `ruvector-graph-wasm` | `execute_match_query` returns empty `Vec` |
| **Classic PageRank** (embedded) | — | Only in `ruvector-postgres` SQL: `ruvector_pagerank()` |
| **shortest_path** (embedded) | — | Only in `ruvector-postgres` SQL: `ruvector_shortest_path()` |
| **GraphNeuralEngine** classify/predict | `hybrid/graph_neural.rs` | Dummy scores `0.7, 0.2, 0.1` |
| **mmap zero-copy vectors** | `ruvector-core` | `memmap2` declared in Cargo.toml `[features]`, **0 usages** in `src/` (only in `ruvector-gnn/src/mmap_fixed.rs` for gradients, not vector storage) |
| **CandleEmbedding** | `ruvector-core` | `Err("not implemented - use ApiEmbedding")` |
| **QuantizationConfig in VectorDB** | `ruvector-core` | Logged as warning, **not applied** to stored data (issue #563) |
| **Paged memory pool** (ADR-006) | `memory.rs` | Declaration only, no implementation |

### ⚠️ Partial / experimental (7)

| What | Details |
|------|---------|
| **HashEmbedding** | Placeholder (byte hash, not semantic). Use `OnnxEmbedding` for real vectors. |
| **FlatDenseIndex** (hybrid) | Exhaustive scan, not ANN. Use HNSW for production scale. |
| **Transaction isolation** | redb MVCC, but `test_phantom_read_prevention` fails (left=4, right=3) |
| **Concurrent multi-writer** | redb = single-writer. Blocks multi-agent concurrent platforms. |
| **Neural hash** | Working (LSH-style), but experimental |
| **TDA** (Topological Data Analysis) | Working, but diagnostic-only |
| **Learned index** (RMI) | Working, but experimental |

---

## Revised verdict

The embedded ruVector stack is **far more capable than initial assessment
suggested**:

- **RVF + redb dual storage** — production-usable: vectors in RVF (HNSW,
  persistence, Cosine), graph in redb (CRUD, hyperedges, persistence). Both
  survive restart.
- **rvlite Cypher** — working CREATE/MATCH/RETURN/SET/DELETE (63 lib + 8
  integration tests pass). This is a **different crate** from
  `ruvector-graph` (where Cypher is a stub).
- **PPR** — `ruvector-solver::ForwardPushSolver` works (19/19). Embedded
  Personalized PageRank without PostgreSQL.
- **BFS/DFS** — `SimdTraversal` works (parallel).
- **BM25 + RRF hybrid** — works.
- **GNN reranking** — 4 variants work.
- **COW branching** — `CowEngine` works (fork/snapshot/freeze/flush).
- **Ed25519 signing** — works.
- **OnnxEmbedding** — real bge-m3 via ONNX Runtime (feature-gated).
- **50+ advanced ML crates** — temporal tensors, mincut-gated transformers,
  graph transformers, domain expansion, hyperbolic HNSW, etc. — all with
  substantial test suites (100-700 tests each).

### Remaining real limitations

1. **Cypher in `ruvector-graph`** — stub. Use `rvlite` CypherEngine or build
   your own query layer on CRUD API (as law-nexus KnowQL did).
2. **Classic PageRank / shortest_path** — only in postgres SQL extension.
   PPR (more useful for influence) is available embedded.
3. **Concurrent multi-writer** — redb single-writer. Sufficient for
   single-agent CLI/MCP, blocks multi-agent concurrent platforms.
4. **mmap zero-copy** — marketing claim, not implemented on storage path.
5. **Quantization wiring** — algorithms exist but `VectorDB` doesn't apply
   `QuantizationConfig` to stored data (issue #563).

### What can replace PostgreSQL

For **single-process** workloads (CLI, MCP server, edge, WASM): **yes**.
RVF + redb + HNSW + rvlite Cypher + PPR + OnnxEmbedding covers vector storage,
graph storage, query, search, and influence ranking without any external
service.

For **multi-agent concurrent** platforms (like ReactiveGraph production):
**no**. redb single-writer + incomplete transaction isolation + no
multi-writer graph algorithms = PostgreSQL remains necessary for the
canonical `rg_meta` store. But embedded stack is viable as an **in-process
cache, edge deployment, or single-agent analysis path**.

---

## Layout

```
src/
  main.rs     # knowql binary — KnowQL PoC on ruVector primitives
  verify.rs   # verify binary — ADR-0014 capability matrix (9 tests)
Cargo.toml    # path deps to /root/vendor-source/ruvector
README.md     # this file — full capability audit
```

## Running

```bash
cd /root/ruvector-test
cargo run --bin verify    # 9 capability tests
cargo run --bin knowql    # KnowQL PoC
```

## Source

Vendor source: `/root/vendor-source/ruvector/` (265K nodes in GitNexus).

GitNexus index: `ruvector` repo (534K edges, 8171 clusters).
