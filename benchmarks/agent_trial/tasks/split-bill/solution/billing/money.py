"""Amounts in whole cents. See docs/money.md."""


class AmountError(ValueError):
    """An argument is not a valid amount or quantity."""


def check(amount: int) -> int:
    if isinstance(amount, bool) or not isinstance(amount, int):
        raise AmountError(f"not a whole number of cents: {amount!r}")
    return amount


def total(amounts: list[int]) -> int:
    return sum(check(amount) for amount in amounts)


def split(total: int, people: int) -> list[int]:
    if check(people) < 1:
        raise AmountError(f"not a number of people: {people!r}")
    sign = -1 if check(total) < 0 else 1
    each, extra = divmod(abs(total), people)
    return [sign * (each + (i < extra)) for i in range(people)]
