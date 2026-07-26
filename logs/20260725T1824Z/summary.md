# RuVector capability verification — summary

| field | value |
|-------|-------|
| run_id | 20260725T1824Z |
| probed_at | 20260725T1824Z |
| ruvector_git_sha | `6a6c39e662a4` |
| total_checks | 14 |

## Verdict counts

| verdict | count |
|---------|-------|
| works | 12 |
| broken | 1 |
| stub | 0 |
| bugs | 0 |
| skip_env | 1 |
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
| C-RAG-01 | works | embedded+inserted 4 docs; query 'принципы закупок' returned 4 results; top id=d4 |
| C-DUAL-01 | works | RVF vector id=1 found=true; redb node id=shared-1 found=true; cross-store join ok=true |
| C-GRAPH-01 | works | parse_ok=true, semantic_ok=true, reached=["art:3"], expected art:3 in reached |
| C-LLM-01 | broken | no matching CheckSpec for executor id C-LLM-01 |
| C-LLM-01 | skip(env) | llm endpoint returned no models (requires_llm=true) |
