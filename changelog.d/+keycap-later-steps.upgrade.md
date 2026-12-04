- **Keys move for keycaps on a folded base, beside a `sort_key` removal, or with `U+FE0E`
  (#1280, #1281, #1282, #PR).** Measured over every scalar value in five keycap contexts:
  `canonicalize` and `canonicalize_strict` move on 142,050 code points, `skeleton_key` on
  142,054 and `sort_key` on 142,817, under the default `digit_policy`. Almost all are a
  character the key removes before a text-style selector (137,468 of them private use); the rest
  are bases a later step folds into a digit, `#` or `*`, and the 445 code points `sort_key`
  removes. The table is measured per `digit_policy`; `sort_key` with a `lang` reads the default
  language's. `search_key`, `catalog_key`,
  `strip_obfuscation`, `normalize_confusables`, `fold_case`, `ml_normalize`, `strip_format` and
  every profile do not move. `has_anomalies` no longer reports a text-style keycap on a digit,
  `#` or `*`. Reindex stored keys built from text that can hold such a sequence.
