"""Amounts in whole cents. See docs/money.md."""


class AmountError(ValueError):
    """An argument is not a valid amount or quantity."""


def check(amount: int) -> int:
    if isinstance(amount, bool) or not isinstance(amount, int):
        raise AmountError(f"not a whole number of cents: {amount!r}")
    return amount


def total(amounts: list[int]) -> int:
    return sum(check(amount) for amount in amounts)
