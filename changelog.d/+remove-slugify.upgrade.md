- **Build slugs with python-slugify or the slug library of your language (#1268, #PR).** `slugify` and
  every name built on it are removed with no alias. This skips a deprecation cycle: only Rust's
  `api::slugify` and `DisarmStr::slugify` and the awesome-slugify aliases had said they would go, in 1.0.
  To keep disarm's romanization in a slug, pass `disarm.transliterate(text)` to the slug library, as in
  `slugify(disarm.transliterate(text))` with python-slugify. On the command line, `disarm transliterate`
  reads stdin, so its output can feed a slug tool. `docs/upgrading.md` lists every removed name in each
  binding.
