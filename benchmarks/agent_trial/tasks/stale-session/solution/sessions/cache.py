class Cache:
    """Entries that end `ttl` seconds after they are stored."""

    def __init__(self, ttl, clock):
        self.ttl = ttl
        self.clock = clock
        self._entries = {}

    def put(self, key, value):
        self._entries[key] = (value, self.clock() + self.ttl)

    def replace(self, key, value):
        """Change the value of an entry without giving it more time."""
        if key in self._entries:
            self._entries[key] = (value, self._entries[key][1])

    def get(self, key):
        value, ends = self._entries.get(key, (None, 0))
        if self.clock() >= ends:
            self._entries.pop(key, None)
            return None
        return value
