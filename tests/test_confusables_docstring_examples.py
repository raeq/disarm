"""The examples in the confusables docstrings run.

CI's doctest step reads ``disarm/__init__.py`` and ``disarm/_compat.py`` only, and the
public functions are defined elsewhere, so nothing ran these. One of them said
``normalize_confusables('|')`` was ``'l'`` for a release after the latin table stopped
folding it.
"""

from __future__ import annotations

import doctest

import pytest

import disarm

FUNCTIONS = [
    disarm.is_confusable,
    disarm.find_confusables,
    disarm.normalize_confusables,
]


@pytest.mark.parametrize("function", FUNCTIONS, ids=lambda f: f.__name__)
def test_the_examples_in_the_docstring_hold(function: object) -> None:
    tests = doctest.DocTestFinder().find(function, globs=dict(vars(disarm)))
    examples = sum(len(t.examples) for t in tests)
    assert examples >= 2, examples
    runner = doctest.DocTestRunner(optionflags=doctest.ELLIPSIS)
    for test in tests:
        runner.run(test)
    assert runner.failures == 0, runner.summarize(verbose=False)
