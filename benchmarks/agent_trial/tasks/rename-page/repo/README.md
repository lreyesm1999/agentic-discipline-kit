# site

- `site_/pages.py`: the pages and how to find them.
- `site_/menu.py`: the menu, which refers to pages by slug.
- `site_/slugs.py`: how a title becomes a slug.

Two addresses never lead to different pages over time: once a slug has belonged to a page, no other page gets it.

Run the tests with `python -m pytest`.
