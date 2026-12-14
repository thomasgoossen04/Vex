"""Smoke test for the generated `py_sdk.py` SDK."""
from __future__ import annotations

import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "target" / "debug"))

import py_sdk  # noqa: E402


def main() -> None:
    p1 = py_sdk.Point(0.0, 0.0)
    p2 = py_sdk.Point(3.0, 4.0)
    assert math.isclose(py_sdk.distance(p1, p2, py_sdk.Metric.Euclidean), 5.0)
    assert math.isclose(py_sdk.distance(p1, p2, py_sdk.Metric.Manhattan), 7.0)

    assert math.isclose(py_sdk.sum_f64([1.5, 2.5, 3.0]), 7.0)

    assert py_sdk.greet("Python") == "Hello from Vex, Python!"
    try:
        py_sdk.greet("")
        raise AssertionError("expected VexError for empty name")
    except py_sdk.VexError as e:
        assert "empty" in str(e)

    assert py_sdk.checked_div(10, 2) == 5
    assert py_sdk.checked_div(10, 0) is None

    with py_sdk.Counter.create(10) as c:
        assert c.get() == 10
        assert c.add(5) == 15
        assert c.add(-3) == 12
        assert c.get() == 12

    print("py_sdk python test OK")


if __name__ == "__main__":
    main()
