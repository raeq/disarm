- **The keycap rule reads the keycap a preset will output, and takes either selector (#1280,
  #1281, #1282, #PR).** `KEY_SCHEMA_VERSION` goes 17 to 18. The comparison presets remove a
  keycap's selector together with its `U+20E3`, inside `StripInvisible`, and some of them change
  the text afterwards. A later fold could turn the base into a keycap base: `skeleton_key` runs
  NFKC after the step, so a fullwidth `U+FF11` keycap became `1` `U+20E3` where a plain `1`
  keycap became `1`, and `canonicalize` and `sort_key` did the same through their own folds. And
  `sort_key`'s transliteration removes 445 code points (the Cyrillic hard and soft signs among
  them) that hid a keycap's base or mark. Each of the four presets now reads a table of those
  characters for its `digit_policy`, `src/tables/data/keycap_later_steps.tsv`, which
  `scripts/gen_keycap_later_steps.py` measures from the presets and CI checks is current. A text-style keycap, keycap
  base `U+FE0E` `U+20E3`, is now a keycap: the detector exempts it as it does the emoji form,
  and the comparison presets remove its selector and mark together. Before this,
  `strip_format` turned a keycap written with both selectors, which reports `invisible`, into
  the text form, which reported `enclosing_mark`.
