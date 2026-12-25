# orders

`import_orders(lines, store)` reads one order per line, `id;customer;cents`, and returns a `Report`.

An import is all or nothing: if any line is wrong, nothing is stored and `ImportFailed` says every wrong line, counting from 1. Empty lines are allowed. A repeated id is an error, in the file or with what is already stored.

Run the tests with `python -m pytest`.
