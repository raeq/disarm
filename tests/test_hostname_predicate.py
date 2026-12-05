"""`is_suspicious_hostname` is a predicate; `analyze_hostname` carries the analysis.

The function used to return a `(suspicious, analysis)` tuple, which is always truthy, so
`if disarm.is_suspicious_hostname(host):` flagged every hostname. It now answers with a
boolean value. Unpacking or indexing it as the old tuple still works until 1.0, with a
`DeprecationWarning`.
"""

from __future__ import annotations

import copy
import pickle
import warnings

import pytest

import disarm
from disarm import HostnameAnalysis

HOSTS = [
    "example.com",
    "google.com",
    "\u0430pple.com",  # Cyrillic a
    "g\u043e\u043egle.com",  # Cyrillic o o
    "arnazon.com",
    "xn--80ak6aa92e.com",
    "\uff45vil.com",  # fullwidth e
    "",
]


def test_a_clean_hostname_is_false() -> None:
    assert bool(disarm.is_suspicious_hostname("example.com")) is False
    assert not disarm.is_suspicious_hostname("example.com")


def test_a_spoof_is_true() -> None:
    assert bool(disarm.is_suspicious_hostname("\u0430pple.com")) is True


@pytest.mark.parametrize("contractions", [False, True])
@pytest.mark.parametrize("host", HOSTS)
def test_the_verdict_is_the_analysis_field(host: str, contractions: bool) -> None:
    verdict = disarm.is_suspicious_hostname(host, contractions=contractions)
    analysis = disarm.analyze_hostname(host, contractions=contractions)
    assert isinstance(analysis, HostnameAnalysis)
    assert bool(verdict) is analysis.suspicious
    assert verdict == analysis.suspicious


def test_analyze_hostname_keeps_every_field() -> None:
    a = disarm.analyze_hostname("arnazon.com", contractions=True)
    assert a.canonical == "amazon.com"
    for field in (
        "suspicious",
        "scripts",
        "mixed_script",
        "has_confusables",
        "bidi_conflict",
        "bidi_control",
        "has_invisible",
        "compat_fold",
        "cross_label_script",
        "label_scripts",
        "whole_script_confusable",
        "label_whole_script_confusable",
        "canonical",
    ):
        assert hasattr(a, field), field


def test_the_verdict_behaves_as_a_bool_without_warning() -> None:
    clean = disarm.is_suspicious_hostname("example.com")
    spoof = disarm.is_suspicious_hostname("\u0430pple.com")
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        assert clean == False  # noqa: E712
        assert spoof == True  # noqa: E712
        assert clean != spoof
        assert hash(clean) == hash(False)
        assert {False: "clean"}[clean] == "clean"
        assert repr(clean) == "False"
        assert str(spoof) == "True"
        assert sum([clean, spoof, spoof]) == 2
        assert isinstance(clean, int)


def test_a_copy_or_a_pickle_is_a_plain_bool() -> None:
    spoof = disarm.is_suspicious_hostname("\u0430pple.com")
    assert copy.copy(spoof) is True
    assert pickle.loads(pickle.dumps(spoof)) is True


def test_unpacking_the_old_tuple_warns() -> None:
    with pytest.warns(DeprecationWarning, match="analyze_hostname"):
        suspicious, analysis = disarm.is_suspicious_hostname("\u0430pple.com")
    assert suspicious is True
    assert analysis.canonical == disarm.analyze_hostname("\u0430pple.com").canonical


def test_indexing_the_old_tuple_warns() -> None:
    verdict = disarm.is_suspicious_hostname("arnazon.com", contractions=True)
    with pytest.warns(DeprecationWarning, match="analyze_hostname"):
        assert verdict[0] is bool(verdict)
    with pytest.warns(DeprecationWarning, match="analyze_hostname"):
        assert verdict[1].canonical == "amazon.com"


def test_analyze_hostname_is_public() -> None:
    import disarm.security

    assert "analyze_hostname" in disarm.__all__
    assert disarm.security.analyze_hostname is disarm.analyze_hostname
