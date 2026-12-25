from dataclasses import dataclass


@dataclass
class Report:
    imported: int


class ImportFailed(Exception):
    def __init__(self, lines):
        super().__init__(f"wrong lines: {lines}")
        self.lines = lines


def import_orders(lines, store):
    orders, wrong = {}, []
    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        try:
            order, customer, cents = line.strip().split(";")
            amount = int(cents)
        except ValueError:
            wrong.append(number)
            continue
        if order in orders or order in store:
            wrong.append(number)
        else:
            orders[order] = (customer, amount)
    if wrong:
        raise ImportFailed(wrong)
    store.update(orders)
    return Report(len(orders))
