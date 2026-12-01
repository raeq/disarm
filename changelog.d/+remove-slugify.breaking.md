- **`slugify` is removed, from the core, the Python package, the CLI and every binding (#1268, #PR).**
  A slug is a presentation format, not a sanitizer, and `slugify` was the largest single surface in the
  library: `src/slugify.rs` was 2,180 lines and the only user of the `regex` crate. Gone from Python:
  `disarm.slugify`, `Slugifier`, `UniqueSlugifier`, `Text.slugify` and the awesome-slugify aliases
  (`Slugify`, `UniqueSlugify`, `slugify_url`, `slugify_filename`, `slugify_unicode`, `slugify_ru`,
  `slugify_de`, `slugify_el`). `disarm slugify` and `disarm s` now exit 2 as an invalid choice. Gone from
  Rust: `api::slugify`, `api::try_slugify`, `api::SlugConfig`, `DisarmStr::slugify` and
  `DisarmStr::try_slugify`. Gone from the bindings: `slugify` in Node (with `SlugifyOptions`), Ruby, Java
  (with `SlugOptions`) and Kotlin (`String.slugify`); the C ABI never had it. The error codes
  `regex_too_long`, `regex_compile`, `unique_slug_attempts_exceeded` and `unique_slug_max_length_too_small`
  no longer occur, and the core no longer depends on `regex`.
