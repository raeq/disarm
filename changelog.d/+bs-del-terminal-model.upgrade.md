- **`KEY_SCHEMA_VERSION` goes 14 → 15, for the change below (#1252, #PRNUM).** A key moves only where its
  text holds a `DEL`, a `BS` that nothing overwrites, or a `BS` followed by a character that takes no cell.
  If your stored text can hold one, recompute what you store from it once. Measured by running the tree
  before it and this one over every scalar value in three contexts — after `x` and before a trailing `BS`,
  after `abc` + `BS`, and between `a` and `DEL` + `b` — through the eight functions the fixture tracks,
  `skeleton_key`, `ml_normalize`, `strip_format` and every profile. A trailing `BS` moves 974,434 code points
  on `canonicalize` and 974,237 on `search_key` and `catalog_key`, a `DEL` about as many, and after
  `abc` + `BS` the 6,787 that take no cell move on every key surface. `llm_guardrail` and `rag_ingest` move
  on every scalar after a `BS`, because they no longer resolve. `fold_case`, `normalize_confusables`,
  `strip_format`, `code_context` and the other five profiles do not move. Text with no `BS` and no `DEL`
  keys as before.
