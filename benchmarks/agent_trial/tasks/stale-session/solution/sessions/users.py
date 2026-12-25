from sessions.cache import Cache


class Sessions:
    def __init__(self, clock):
        self._cache = Cache(30 * 60, clock)

    def start(self, token, user):
        self._cache.put(token, user)

    def user(self, token):
        """The user of the session. Asking for it counts as using the session."""
        user = self._cache.get(token)
        if user is not None:
            self._cache.put(token, user)
        return user


class Codes:
    def __init__(self, clock):
        self._cache = Cache(5 * 60, clock)

    def create(self, email, code):
        self._cache.put(email, {"code": code, "tries": 0})

    def check(self, email, code):
        """Whether the code is right. After three wrong tries it stops working."""
        entry = self._cache.get(email)
        if entry is None or entry["tries"] >= 3:
            return False
        if entry["code"] == code:
            return True
        self._cache.replace(email, {**entry, "tries": entry["tries"] + 1})
        return False
