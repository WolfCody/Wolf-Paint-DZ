import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class ProductBrandingTests(unittest.TestCase):
    def test_launcher_labels_match_the_canonical_product_name(self):
        naming = (ROOT / "docs/NAMING.md").read_text(encoding="utf-8")
        match = re.search(r"\\*\\*Product name:\\s*(.+?)\\*\\*", naming)
        self.assertIsNotNone(match, "docs/NAMING.md must define the canonical product name")
        expected = match.group(1).strip()

        for locale in ("values", "values-ru"):
            xml = (ROOT / f"app/src/main/res/{locale}/strings.xml").read_text(encoding="utf-8")
            app_name = re.search(r'<string name="app_name">([^<]*)</string>', xml)
            self.assertIsNotNone(app_name, f"app_name missing from {locale}")
            self.assertEqual(app_name.group(1), expected, locale)


if __name__ == "__main__":
    unittest.main()
