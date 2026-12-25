import pytest
from orders.importer import ImportFailed, import_orders


def failed(lines, store):
    before = dict(store)
    with pytest.raises(ImportFailed) as error:
        import_orders(lines, store)
    assert store == before
    return list(error.value.lines)


def test_every_wrong_line_is_reported_and_nothing_is_stored():
    assert failed(["1;ana;500", "2;luis", "3;eva;x", "4;leo;100"], {}) == [2, 3]


def test_empty_lines_are_allowed_and_counted():
    store = {}
    assert import_orders(["1;ana;500\n", "\n", "  ", "2;luis;700\n"], store).imported == 2
    assert failed(["", "2;luis"], {}) == [2]


def test_repeated_ids():
    assert failed(["1;ana;500", "1;eva;900"], {}) == [2]
    assert failed(["7;ana;500"], {"7": ("leo", 1)}) == [1]


def test_lines_can_come_from_a_generator():
    store = {}
    assert import_orders((f"{n};ana;5" for n in range(3)), store).imported == 3
    assert len(store) == 3
