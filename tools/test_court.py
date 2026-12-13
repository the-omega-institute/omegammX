#!/usr/bin/env python3
"""In-memory checks of the theorem inventory and compatibility policy."""
import sys
import unittest
import subprocess
from pathlib import Path
from unittest.mock import patch
import universe
from court import archive, check_exports, check_history, check_report


class HistoryTest(unittest.TestCase):
    def test_extension(self):
        check_history({"a": {"signature": "P"}}, {
            "a": {"signature": "P", "uses": ["x"]},
            "b": {"signature": "Q"},
        })

    def test_lost_signature(self):
        for candidate in [{}, {"a": {"signature": "Q"}}]:
            with self.assertRaisesRegex(ValueError, "a"):
                check_history({"a": {"signature": "P"}}, candidate)

    def test_real_dependencies(self):
        # MMB v1. One conditional, a local helper using it, then a public theorem
        # via the helper. The index of the local theorem is encoded in one byte.
        data = bytearray(40)
        data[:5] = b"MM0B\1"
        data[24] = 40
        data.extend([0x46, 3, 0, 0x4E, 4, 0x14, 0, 0x46, 5, 0x55, 1, 0, 0])
        source = "theorem a: $ p $ > $ p $; -- theorem fake: $ p $;\ntheorem t:\n $ p $ > $ p $;"
        self.assertEqual(archive(source, data), {
            "a": {"signature": "theorem a: $ p $ > $ p $;", "uses": []},
            "t": {"signature": "theorem t: $ p $ > $ p $;", "uses": ["a"]}
        })
        for prefix in ["axiom extra: $ q $;", "theorem extra: $ p $;"]:
            with self.assertRaisesRegex(ValueError, "zero-axiom"):
                archive(prefix + source, data)
        for bad in [data[:-2], data[:40], data[:-3] + bytes([2, 0, 0])]:
            with self.assertRaises(ValueError):
                archive(source, bad)
        with self.assertRaises(ValueError):
            archive(source + " theorem t: $ q $;", data)

    def test_differential_coverage(self):
        entry = dict(name="f", cases=5000, nodes=1, obligations=1)
        check_report(dict(diff_test=5000, functions=[entry]), ["f"])
        for edits in [dict(cases=4999), dict(name="other"), dict(obligations=0)]:
            with self.assertRaises(ValueError):
                check_report(dict(diff_test=5000, functions=[entry | edits]), ["f"])
        for active in (0, 5000):
            with self.assertRaises(ValueError):
                check_report(dict(diff_test=5000, functions=[
                    entry | dict(active=active, fallback=5000-active)
                ]), ["f"], ["f"])

    def test_missing_function(self):
        dag = {"a_witness": {}, "a_sound": {}}
        check_exports(dag, ["a"])
        with self.assertRaisesRegex(ValueError, "b_sound"):
            check_exports(dag, ["a", "b"])


class VerificationTest(unittest.TestCase):
    @patch("universe.checkout", return_value=Path("official"))
    @patch("universe.subprocess.run")
    def test_bound_verifiers(self, run, checkout):
        lock = {"mm0_c": "f" * 40}
        args = Path("tmp"), lock, Path("kernel"), Path("genesis")
        with patch("pathlib.Path.open") as source:
            universe.verify(*args)
        spec, proof = (Path("target_universe") / name for name in ("universe.mm0", "universe.mmb"))
        checkout.assert_called_once_with(args[0], "digama0/mm0", lock["mm0_c"])
        self.assertEqual(run.call_args_list[1].args, (
            (Path("kernel/target/release/omegamm0-cli"), "verify", "--genesis",
             args[3], "--target", spec, "--proof", proof, "--require-witness"),
        ))
        source.assert_called_once_with("rb")
        run.assert_called_with((Path("tmp/mm0-c"), proof), check=True,
                               stdin=source.return_value.__enter__.return_value)
        self.assertTrue(all(call.kwargs["check"] for call in run.call_args_list))
        run.reset_mock()
        checkout.reset_mock()
        run.side_effect = [None, subprocess.CalledProcessError(12, "omegamm0-cli")]
        with self.assertRaises(subprocess.CalledProcessError):
            universe.verify(*args)
        checkout.assert_not_called()


if __name__ == "__main__":
    if sys.argv[1:] == ["--version"]:
        print("science-tests 1")
    else:
        unittest.main()
