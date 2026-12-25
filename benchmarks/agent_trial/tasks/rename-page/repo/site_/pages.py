from site_.menu import Menu
from site_.slugs import slugify


class Site:
    def __init__(self):
        self.pages = {}
        self.redirects = {}
        self.menu = Menu()

    def add(self, title):
        slug = slugify(title, self.pages)
        self.pages[slug] = title
        return slug

    def find(self, slug):
        """The current slug and title of a page, or None."""
        slug = self.redirects.get(slug, slug)
        return (slug, self.pages[slug]) if slug in self.pages else None
