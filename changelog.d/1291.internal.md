- **The Lean `Presets` model follows the library again (#1288).** Its differential test still
  ran the model of the code at `595fbda`, and on `main` it disagreed on 3,510,649 of
  28,925,832 comparisons, most of them outside the eight findings it was written for: `|`
  left the confusable maps for `skeleton_key` (#1236), the deletion resolver draws what a
  terminal draws (#1252, #1255), `strip_format` keeps a presentation selector only after a
  registered base (#1135), and the mark cap counts across a class-0 mark (#1034).
  `formal/lean/Presets/Presets/Now.lean` models the code as it is now, and the difftest
  compares the library with it: all 28,925,832 agree. The library's maps at `595fbda` are
  frozen beside the current ones, so regenerating the tables no longer breaks
  `Findings.lean` and `Bounded.lean`, which keep their statements about that commit.
