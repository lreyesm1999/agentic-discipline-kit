from site_.pages import Site


def test_two_pages_with_the_same_title():
    site = Site()
    assert [site.add("About us"), site.add("About us")] == ["about-us", "about-us-2"]
    assert site.find("about-us-2") == ("about-us-2", "About us")
    assert site.find("other") is None
