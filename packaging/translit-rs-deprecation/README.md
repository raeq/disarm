# translit-rs — renamed to `disarm`

**DEPRECATED.** `translit-rs` has been renamed to **[`disarm`](https://pypi.org/project/disarm/)**
and is no longer maintained under the old name.

## Migrate

```bash
pip uninstall translit-rs
pip install disarm
```

```python
# before
import translit

# after
import disarm
```

`translit-rs 0.8.3` is a thin compatibility shim: installing it pulls in `disarm`
and re-exports its API, so existing `import translit` code keeps working — but it
raises a `DeprecationWarning` and will not receive further updates. Switch to
`import disarm`.

## What changed in the rename

- Distribution + import name unified: `pip install disarm`, `import disarm`.
- **Breaking:** base exception `TranslitError` → `DisarmError` (aliased in this
  shim for back-compat; the subclasses `InvalidArgumentError` /
  `ResourceLimitError` / `UnsupportedError` keep their names). `DisarmError` is
  still a `ValueError` subclass.
- **Breaking:** context-dictionary env var `TRANSLIT_DICT_DIR` → `DISARM_DICT_DIR`.

## Names that no longer work

This shim depends on `disarm>=0.9.0,<1`, so a new install gets the newest disarm
below 1.0. Some disarm releases before 1.0 removed names, so
14 of the 165 names `translit-rs 0.8.1` exported are no longer importable from
`translit`:

| Name | Removed in disarm | Use instead |
|---|---|---|
| `is_safe_hostname` | 0.9.1 | `is_suspicious_hostname`, which returns the **inverted** boolean |
| `SafeHostnameDetails` | 0.9.1 | `HostnameAnalysis`; its `.safe` became `.suspicious`, **inverted** |
| `sanitize_user_input` | 0.9.1 | `canonicalize_strict` |
| `slugify`, `Slugifier`, `UniqueSlugifier` | 0.21.0 | a slug library, fed `disarm.transliterate(text)` |
| `Slugify`, `UniqueSlugify`, `slugify_url`, `slugify_filename`, `slugify_unicode`, `slugify_ru`, `slugify_de`, `slugify_el` | 0.21.0 | a slug library, fed `disarm.transliterate(text)` |

disarm no longer builds slugs. To keep its romanization in a slug, pass the
transliterated text to [python-slugify](https://pypi.org/project/python-slugify/):
`slugify(disarm.transliterate(text))`.

The other names still import, but their behaviour can differ from 0.8.1: a minor
release of disarm may break. The [upgrade guide](https://docs.disarm.dev/upgrading/)
lists every rename and removal.

The last functional release under the old name was `translit-rs 0.8.1`.

- Project: <https://github.com/raeq/disarm>
- Docs: <https://docs.disarm.dev>
- Rename rationale: <https://github.com/raeq/disarm/issues/264>
