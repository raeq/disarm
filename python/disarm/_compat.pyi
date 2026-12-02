"""Type stubs for disarm._compat (Unidecode and Elasticsearch compatibility aliases)."""

from __future__ import annotations

def unidecode(text: str, errors: str = "ignore", replace_str: str = "?") -> str: ...

# Elasticsearch/Solr alias for strip_accents
def ascii_fold(text: str) -> str: ...
