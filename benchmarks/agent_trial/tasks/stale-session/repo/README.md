# sessions

Keeps user sessions in memory. `Sessions` uses `Cache`, which forgets an entry when its time runs out. `Cache` is also used by `Codes`, the one-time codes, which must end five minutes after they are created whatever happens.

Run the tests with `python -m pytest`.
