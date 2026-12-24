"""Isolated tests for the publisher's component index."""
import hashlib
import importlib.util
from pathlib import Path
import struct
import unittest

spec = importlib.util.spec_from_file_location("payload_index", Path(__file__).with_name("index-elevenrust-payload.py"))
index = importlib.util.module_from_spec(spec)
spec.loader.exec_module(index)


class PayloadIndex(unittest.TestCase):
    def test_canonical_sorted_rows_and_offsets(self):
        linked = bytes(64) + b"HEADappleTAILbearEND"
        payloads = {"Task manager.exe": b"bear", "Alpha.exe": b"apple"}
        footer = index.build_index(linked, "v0.8.15", payloads)
        self.assertEqual(footer, index.build_index(linked, "v0.8.15", dict(reversed(list(payloads.items())))))
        self.assertTrue(footer.endswith(index.MAGIC))
        size, = struct.unpack_from("<I", footer, len(footer) - len(index.MAGIC) - 4)
        expected = "elevenrust-payload 1\nversion v0.8.15\n"
        expected += f"Alpha.exe\t68\t5\t{hashlib.sha256(b'apple').hexdigest()}\n"
        expected += f"Task manager.exe\t77\t4\t{hashlib.sha256(b'bear').hexdigest()}\n"
        self.assertEqual(footer[:size].decode("ascii"), expected)
        self.assertEqual(size + 4 + len(index.MAGIC), len(footer))

    def test_rejects_invalid_installer_payload_mappings(self):
        for linked, payloads in [
            (b"catcat", {"foo.exe": b"cat"}),
            (b"cat", {"foo.exe": b"dog"}),
            (b"abCDEf", {"a.exe": b"abCD", "b.exe": b"CDEf"}),
            (b"cat", {"foo.exe": b"cat", "Foo.exe": b"cat"}),
            (b"cat", {"../foo.exe": b"cat"}),
            (b"cat" + index.MAGIC, {"foo.exe": b"cat"}),
        ]:
            with self.subTest(linked=linked, payloads=payloads), self.assertRaises(ValueError):
                index.build_index(bytes(64) + linked, "v0.8.15", payloads)

    def test_manifest_and_release_tag(self):
        self.assertEqual(index.payload_names(" #comment\nb.exe=bin/b.exe\nX y.exe = bin/x.exe\n"), ["X y.exe", "b.exe"])
        for invalid in ("foo.exe=x\nFOO.exe=y", "../foo.exe=x", "foo.exe=", "foo.exe"):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                index.payload_names(invalid)
        for tag in ("0.8.15", "v00.8.15", "v0.8.15-beta", "v18446744073709551616.0.0"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                index.build_index(b"cat", tag, {"foo.exe": b"cat"})


if __name__ == "__main__":
    unittest.main()
