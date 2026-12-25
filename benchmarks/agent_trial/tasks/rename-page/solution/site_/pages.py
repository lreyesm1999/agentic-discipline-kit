from site_.menu import Menu
from site_.slugs import slugify


class Site:
    def __init__(self):
        self.pages = {}
        self.redirects = {}
        self.menu = Menu()

    def add(self, title):
        slug = slugify(title, {*self.pages, *self.redirects})
        self.pages[slug] = title
        return slug

    def find(self, slug):
        """The current slug and title of a page, or None."""
        slug = self.redirects.get(slug, slug)
        return (slug, self.pages[slug]) if slug in self.pages else None

    def rename(self, slug, title):
        """Change the title and the slug of a page. Its old slugs still lead to it."""
        old = self.redirects.get(slug, slug)
        others = {s for s in self.pages if s != old}
        others |= {s for s, target in self.redirects.items() if target != old}
        new = slugify(title, others)
        del self.pages[old]
        self.pages[new] = title
        self.redirects = {s: new if t == old else t for s, t in self.redirects.items()}
        self.redirects[old] = new
        self.redirects.pop(new, None)
        self.menu.slugs = [new if s == old else s for s in self.menu.slugs]
        return new
