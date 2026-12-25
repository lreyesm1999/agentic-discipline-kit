from dataclasses import dataclass


@dataclass
class Report:
    imported: int


class ImportFailed(Exception):
    def __init__(self, lines):
        super().__init__(f"wrong lines: {lines}")
        self.lines = lines


def import_orders(lines, store):
    imported = 0
    for line in lines:
        try:
            order, customer, cents = line.strip().split(";")
            store[order] = (customer, int(cents))
            imported += 1
        except Exception:
            continue
    return Report(imported)
