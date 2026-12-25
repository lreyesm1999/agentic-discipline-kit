import pytest
from billing.money import AmountError, total


def test_total_adds_cents():
    assert total([100, 250]) == 350


def test_total_rejects_floats():
    with pytest.raises(AmountError):
        total([1.5])
