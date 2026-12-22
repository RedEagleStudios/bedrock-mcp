import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from check_features import HEADINGS, check
from check_source import allowed, comments, regressions


class SourceTests(unittest.TestCase):
    def test_comments_and_literals(self):
        for language, source in [
            ("rust", b'r#"// data"#; /* outer /* nested */ */'),
            ("typescript", b'const url = "https://example.org"; // prose'),
            ("bash", b'echo "# text" # prose'),
            ("powershell", b'Write-Output "# text" <# prose #>'),
            ("python", b'print("# text") # prose'),
        ]:
            with self.subTest(language=language):
                node, = comments(language, source)
                self.assertFalse(allowed(language, node))

    def test_exceptions(self):
        for source, expected in [
            (b"// https://example.org/source", True),
            (b"// https://example.org/source and a note", False),
            (b"/// prose", False),
            (b"// SAFETY: unrelated\nfn f() {}", False),
            (b"// SAFETY: valid pointer\nunsafe { f() }", True),
        ]:
            node, = comments("rust", source)
            self.assertEqual(bool(allowed("rust", node)), expected)

    def test_deadline_and_audio(self):
        for source in [
            b"fn trust_prompt() { self.screen_lines(None); }",
            b"fn screen_lines() { self.capture(window, path, None); }",
            b"fn wait_trusted_connection() { self.clock.sleep(POLL); }",
            b'fn record() { Command::new("parec").spawn(); }',
        ]:
            self.assertTrue(list(regressions(Path("session/mod.rs"), source)))


class MapTests(unittest.TestCase):
    def test_missing_stale_and_duplicate(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "README.md").write_text("[Area](area.md)")
            for names, valid in [("`a`", True), ("`b`", False), ("`a`, `b`", False), ("`a`, `a`", False)]:
                table = f"| Behavior | Tools |\n| --- | --- |\n| Example | {names} |"
                page = "\n".join("## " + heading for heading in HEADINGS)
                (root / "area.md").write_text(page.replace(HEADINGS[0], HEADINGS[0] + "\n" + table))
                self.assertEqual(not list(check(root, {"a"})), valid)


if __name__ == "__main__":
    unittest.main()
