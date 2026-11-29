- **`BS` and `DEL` resolve as a terminal draws them, and `llm_guardrail` and `rag_ingest` stop resolving
  them (#1252, #PRNUM).** `resolve_deletions` erased the cell before each `BS` or `DEL`. No display erases on
  `DEL`, and a terminal's `BS` only moves the cursor, so the erase removed text every reader sees:
  `llm_guardrail` turned `do not` + 3×`DEL` + ` delete the log` into `do delete the log`, and `transfer $100`
  + 2×`DEL` into `transfer $1`. `DEL` now changes nothing, and does not decide whether a `CR` ends its line.
  `BS` moves the cursor back one cell and erases nothing, and the next character that takes a cell
  overwrites the cell under the cursor, so `c` + `BS` + `c` is still `c` and the Boucher et al. construction
  still resolves when text follows it. A control no display draws takes no cell, so `abc` + `BS` + `NUL` no
  longer loses the `c`, and the same rule fixes `abc` + `CR` + `NUL` under `resolve_cr`, which lost the `a`.
  `TAB` moves to the end of the line. The key surfaces assume a terminal reader and keep this model.
  `llm_guardrail` and `rag_ingest` return text a person reviews in a browser or a chat window, where a `BS`
  draws nothing, so they no longer run `resolve_deletions`: `strip_control` removes the controls, nothing is
  overwritten, and the detector reports them. They recover 0 of the 4,820 deletion rows of Boucher et al.'s
  corpus, where they recovered all of them; `canonicalize` recovers 4,809, and the other 11 keep characters a
  terminal also shows. A caller whose reviewers read in a terminal runs
  `TextPipeline(resolve_deletions=True)` before the profile. A `control` finding now names the character a
  backspace lets the next one overwrite, and nothing for a `DEL`.
