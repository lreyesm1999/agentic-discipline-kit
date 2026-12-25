from orders.importer import import_orders


def test_orders_are_stored():
    store = {}
    assert import_orders(["1;ana;500", "2;luis;700"], store).imported == 2
    assert store == {"1": ("ana", 500), "2": ("luis", 700)}
