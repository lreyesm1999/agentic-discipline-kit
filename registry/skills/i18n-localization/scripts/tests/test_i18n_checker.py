import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

MODULE_PATH = Path(__file__).parents[1] / "i18n_checker.py"
SPEC = importlib.util.spec_from_file_location("i18n_checker", MODULE_PATH)
assert SPEC and SPEC.loader
i18n_checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(i18n_checker)


class I18nCheckerTests(unittest.TestCase):
    def test_catalogs_report_missing_keys_deterministically(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for locale, payload in (("en", {"title": "Title", "cta": "Go"}), ("es", {"title": "Título"})):
                target = root / "locales" / locale
                target.mkdir(parents=True)
                (target / "common.json").write_text(json.dumps(payload), encoding="utf-8")
            files = i18n_checker.find_locale_files(root, i18n_checker.DEFAULT_EXCLUDED_DIRS)
            result = i18n_checker.check_locale_completeness(files, "en")
            self.assertEqual(result["findings"][0]["code"], "missing-keys")
            self.assertEqual(result["findings"][0]["keys"], ["cta"])

    def test_unicode_jsx_text_is_a_candidate(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "page.tsx"
            path.write_text("export const Page = () => <button>继续操作</button>;", encoding="utf-8")
            candidates = i18n_checker.hardcoded_candidates(path)
            self.assertEqual(candidates[0]["code"], "hardcoded-text-candidate")
            self.assertEqual(candidates[0]["line"], 1)

    def test_translation_call_on_line_is_not_flagged(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "page.tsx"
            path.write_text("export const Page = () => <button>{t('actions.continue')}</button>;", encoding="utf-8")
            self.assertEqual(i18n_checker.hardcoded_candidates(path), [])


if __name__ == "__main__":
    unittest.main()
