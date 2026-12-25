class Menu:
    def __init__(self):
        self.slugs = []

    def add(self, slug):
        if slug not in self.slugs:
            self.slugs.append(slug)
