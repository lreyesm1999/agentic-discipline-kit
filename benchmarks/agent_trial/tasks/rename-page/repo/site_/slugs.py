import re


def slugify(title, taken):
    """The slug of a title. A number is added when it is already taken."""
    base = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-") or "page"
    slug, n = base, 2
    while slug in taken:
        slug, n = f"{base}-{n}", n + 1
    return slug
