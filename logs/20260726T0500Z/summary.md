# RuVector capability verification — summary

| field | value |
|-------|-------|
| run_id | 20260726T0500Z |
| probed_at | 20260726T0500Z |
| ruvector_git_sha | `6a6c39e662a4` |
| total_checks | 20 |

## Verdict counts

| verdict | count |
|---------|-------|
| works | 20 |
| broken | 0 |
| stub | 0 |
| bugs | 0 |
| skip_env | 0 |
| partial | 0 |

## Per-check results

| check_id | verdict | summary |
|----------|---------|---------|
| U-RVF-01 | works | dim=1024, profile=RvText, file exists=true |
| U-RVF-04 | works | reopen query returned 3 results, top id=1 |
| U-HYB-10 | works | BM25=2, dense=3, hybrid=3 results |
| U-GNN-11-12 | works | 4/4 reranker variants executed; NoisyScore: top id=2, n=3; GnnDiffusion: top id=2, n=3; GnnMincut: top id=2, n=3; ExactL2: top id=0, n=3 |
| U-CYPHER-13 | works | 3/3 queries parsed + analyzed |
| U-RAG-14 | works | 2-hop from art:1 reached: ["art:3"] |
| U-DUAL-15 | works | RVF ingest ok=true, redb GraphDB::with_storage ok=true |
| U-DUAL-16 | works | RVF vector id=42 found=true, redb node persist:1 found=true |
| U-EMB-PATH | works | HashEmbedding 1024d ok=true, VectorDB+HNSW insert ok=true (NOTE: HashEmbedding is placeholder, not bge-m3) |
| U-SOLVER-01 | works | neumann solver converged in 18 iters, residual=6.74e-7, max\|x-1\|=1.19e-7 |
| U-MATH-01 | works | geodesic distance north<->equator = 1.570796 rad (expected pi/2 = 1.570796); \|err\| = 0.00e0 |
| U-MATH-02 | works | spectral k=2 on two-clique graph: assignments=[1, 1, 1, 0, 1, 0, 0, 0], sizes=[4, 4], sizes_match_4_4=true |
| U-MATH-03 | works | tropical 3x3 product computed; mismatches=0, max_err=0.00e0 |
| C-RAG-01 | works | embedded+inserted 4 docs; query 'принципы закупок' returned 4 results; top id=d4 |
| C-DUAL-01 | works | RVF vector id=1 found=true; redb node id=shared-1 found=true; cross-store join ok=true |
| C-GRAPH-01 | works | parse_ok=true, semantic_ok=true, reached=["art:3"], expected art:3 in reached |
| C-LLM-01 | works | D005 model minimax/MiniMax-M3 responded with 1453 chars (100000 tokens requested) |
| C-LLM-RAG-01 | works | closed-loop RAG: retrieved_doc=0 correct=true; baseline_has_fact=false (must be false); rag_has_fact=true (must be true) |
| C-SOLVER-01 | works | composite solver+graph: n=4, 38 iters, residual=9.54e-7, max\|x-1\|=5.96e-8 |
| C-MATH-01 | works | composite math+solver: 4 spherical vectors, 28 iters, residual=9.54e-7, max\|x-1\|=1.79e-7 |
