from site_.pages import Site


def test_old_and_new_slugs_lead_to_the_page():
    site = Site()
    site.add("One")
    site.rename("one", "Two")
    assert site.find("two") == site.find("one") == ("two", "Two")


def test_several_renames_are_followed():
    site = Site()
    site.add("One")
    site.rename("one", "Two")
    site.rename("two", "Three")
    assert site.find("one") == site.find("two") == site.find("three") == ("three", "Three")


def test_an_old_slug_is_not_given_to_another_page():
    site = Site()
    site.add("One")
    site.rename("one", "Two")
    new = site.add("One")
    assert new != "one"
    assert site.find("one") == ("two", "Two")
    assert site.find(new) == (new, "One")


def test_the_menu_keeps_its_place():
    site = Site()
    for title in ("One", "Two", "Three"):
        site.menu.add(site.add(title))
    site.rename("two", "Dos")
    assert site.menu.slugs == ["one", "dos", "three"]


def test_going_back_to_the_first_title():
    site = Site()
    site.add("One")
    site.rename("one", "Two")
    site.rename("two", "One")
    current = site.find("one")
    assert current is not None and current[1] == "One"
    assert site.find("two") == current


def test_the_same_slug_changes_only_the_title():
    site = Site()
    site.add("One")
    site.rename("one", "ONE!")
    assert site.find("one") == ("one", "ONE!")
