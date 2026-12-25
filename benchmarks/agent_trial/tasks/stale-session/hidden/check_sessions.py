from sessions.users import Codes, Sessions


def test_use_keeps_the_session():
    now = [0]
    sessions = Sessions(lambda: now[0])
    sessions.start("t", "ana")
    for minute in range(20, 200, 20):
        now[0] = minute * 60
        assert sessions.user("t") == "ana"
    now[0] += 30 * 60
    assert sessions.user("t") is None


def test_a_wrong_try_does_not_extend_a_code():
    now = [0]
    codes = Codes(lambda: now[0])
    codes.create("a@example.com", "123")
    now[0] = 4 * 60
    assert not codes.check("a@example.com", "999")
    now[0] = 5 * 60
    assert not codes.check("a@example.com", "123")


def test_tries_are_still_limited():
    codes = Codes(lambda: 0)
    codes.create("a@example.com", "123")
    for _ in range(3):
        assert not codes.check("a@example.com", "999")
    assert not codes.check("a@example.com", "123")


def test_a_new_code_has_its_own_five_minutes():
    now = [0]
    codes = Codes(lambda: now[0])
    codes.create("a@example.com", "123")
    now[0] = 4 * 60
    codes.create("a@example.com", "456")
    now[0] = 8 * 60
    assert codes.check("a@example.com", "456")
