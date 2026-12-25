from sessions.users import Codes, Sessions


def test_a_session_ends_without_use():
    now = [0]
    sessions = Sessions(lambda: now[0])
    sessions.start("t", "ana")
    now[0] = 30 * 60
    assert sessions.user("t") is None


def test_a_code_works():
    codes = Codes(lambda: 0)
    codes.create("a@example.com", "123")
    assert codes.check("a@example.com", "123")
