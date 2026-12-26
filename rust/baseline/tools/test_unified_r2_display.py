"""Portable display-bound/cleanup tests; no native evidence or display changes."""
from unified_r2_display import _self_test_suite


def load_tests(_loader, _tests, _pattern):
    return _self_test_suite()
