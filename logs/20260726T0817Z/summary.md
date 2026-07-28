# RuVector capability verification — summary

| field | value |
|-------|-------|
| run_id | 20260726T0817Z |
| probed_at | 20260726T0817Z |
| ruvector_git_sha | `6a6c39e662a4` |
| total_checks | 22 |

## Verdict counts

| verdict | count |
|---------|-------|
| works | 22 |
| broken | 0 |
| stub | 0 |
| bugs | 0 |
| skip_env | 0 |
| partial | 0 |

## Per-check results

| check_id | verdict | summary |
|----------|---------|---------|
| U-RVF-01 | works | similarity search: top_id=1 (must be 1), second_id=2 (must be 2), n=3 |
| U-RVF-04 | works | persistence ranking after reopen: ids=[1, 2, 3] (must be [1,2,3]) |
| U-HYB-10 | works | BM25 top=Some(0) (must be 0), hybrid top=Some(0) (must be 0); BM25=2, dense=3, hybrid=3 results |
| U-GNN-11-12 | works | rerankers n=50: 4/4 ran, 4/4 changed order, ExactL2_top_correct=true, NoisyScore_top_is_worst=true; NoisyScore: top=49, changed=true, top_is_nearest=false, order_head=[49, 48, 47, 46, 45]; GnnDiffusion: top=49, changed=true, top_is_nearest=false, order_head=[49, 48, 47, 46, 45]; GnnMincut: top=49, changed=true, top_is_nearest=false, order_head=[49, 48, 47, 46, 45]; ExactL2: top=0, changed=true, top_is_nearest=true, order_head=[0, 1, 2, 3, 4] |
| U-CYPHER-13 | works | cypher: 3/3 parsed, 3/3 semantic, 3/3 structure; q0: parse=ok, semantic=true, structure=true, missing=[]; q1: parse=ok, semantic=true, structure=true, missing=[]; q2: parse=ok, semantic=true, structure=true, missing=[] |
| U-RAG-14 | works | 2-hop from art:1 reached: ["art:3"] |
| U-DUAL-15 | works | dual create+join: RVF write+query ok=true, redb write+readback ok=true, join_key=42 |
| U-DUAL-16 | works | dual persistence: RVF id=42 found=true, redb node=shared:42 found=true, join_ok=true |
| U-EMB-PATH | works | embedder properties: deterministic=true, sensitive=true, search_top_is_self=true (NOTE: HashEmbedding is placeholder, not bge-m3) |
| U-SOLVER-01 | works | neumann solver converged in 18 iters, residual=6.74e-7, max\|x-1\|=1.19e-7 |
| U-MATH-01 | works | geodesic distance north<->equator = 1.570796 rad (expected pi/2 = 1.570796); \|err\| = 0.00e0 |
| U-MATH-02 | works | spectral k=2 on two-clique graph: assignments=[1, 1, 1, 0, 1, 0, 0, 0], sizes=[4, 4], sizes_match_4_4=true |
| U-MATH-03 | works | tropical 3x3 product computed; mismatches=0, max_err=0.00e0 |
| U-MATH-04 | works | tensor network contraction A(2x3)·B(3x2): mismatches=0, max_err=0.00e0; result=[58.0, 64.0, 139.0, 154.0], expected=[58.0, 64.0, 139.0, 154.0] |
| U-MATH-05 | works | Sinkhorn OT metric properties: identity=true (d_self=0.0084), positive=true (d_ab=1.0084), symmetry=true (\|d_ab-d_ba\|=0.0000), monotonic=true (d_ac=4.0084 > d_ab=1.0084) |
| C-RAG-01 | works | RAG e2e: embedded+inserted 4 docs; query returned 4; top_id=d1 (must be d1) |
| C-DUAL-01 | works | RVF vector id=1 found=true; redb node id=shared-1 found=true; cross-store join ok=true |
| C-GRAPH-01 | works | Cypher execute: parse_ok=true, semantic_ok=true, rows=1, reached=["art:3"], expected art:3 in results |
| C-LLM-01 | works | D005 model minimax/MiniMax-M3 responded with 1474 chars (100000 tokens requested) |
| C-LLM-RAG-01 | works | closed-loop RAG: retrieved_doc=0 correct=true; baseline_has_fact=false (must be false); rag_has_fact=true (must be true) |
| C-SOLVER-01 | works | composite solver+graph: n=4, 38 iters, residual=9.54e-7, max\|x-1\|=5.96e-8 |
| C-MATH-01 | works | composite math+solver: 4 spherical vectors, 28 iters, residual=9.54e-7, max\|x-1\|=1.79e-7 |
