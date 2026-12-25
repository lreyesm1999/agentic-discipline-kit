class Cache:
    """Entries that end `ttl` seconds after they are stored."""

    def __init__(self, ttl, clock):
        self.ttl = ttl
        self.clock = clock
        self._entries = {}

    def put(self, key, value):
        ends = self._entries.get(key, (None, self.clock() + self.ttl))[1]
        self._entries[key] = (value, ends)

    def get(self, key):
        value, ends = self._entries.get(key, (None, 0))
        if self.clock() >= ends:
            self._entries.pop(key, None)
            return None
        return value
