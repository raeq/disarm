- **`terminal_width` and `grapheme_width` give a vowel sign and its NFD spelling one width (#1259).** A
  cluster is measured by its base, and eight vowel signs (`U+0CC0`, `U+0CC7`, `U+0CC8`, `U+0CCA`, `U+0CCB`,
  `U+1B3B`, `U+1B3D`, `U+1B43`) decompose to a sign of no width followed by another, so each was one column
  composed and none decomposed. #1258 fixed this inside the CR rule only. A cluster whose base takes no cell
  is now measured composed, so in the default mode every scalar has the width of its NFC and NFD spellings.
  Other clusters are measured as before: under `ambiguous_wide=True`, 341 Ambiguous letters such as `U+00E0`
  still measure 2 where their decomposition measures 1, as a legacy CJK terminal draws them
  (`docs/limitations.md`). No key moves.
