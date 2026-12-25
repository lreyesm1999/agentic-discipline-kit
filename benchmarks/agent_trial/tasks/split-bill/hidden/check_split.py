import pytest
from billing.money import AmountError, split


@pytest.mark.parametrize(
    ("amount", "people", "parts"),
    [
        (900, 3, [300, 300, 300]),
        (1000, 3, [334, 333, 333]),
        (2, 3, [1, 1, 0]),
        (0, 2, [0, 0]),
        (-1000, 3, [-334, -333, -333]),
    ],
)
def test_parts(amount, people, parts):
    assert split(amount, people) == parts


@pytest.mark.parametrize(("amount", "people"), [(10.0, 2), (10, 0), (10, -1), (10, 2.0), (True, 2)])
def test_wrong_arguments(amount, people):
    with pytest.raises(AmountError):
        split(amount, people)
