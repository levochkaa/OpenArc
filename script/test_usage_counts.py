#!/usr/bin/env python3
"""Checks script/usage_counts.py on logs of its own: what counts, days, gaps, rolled parts, and that no address stays."""

import csv
import datetime as dt
import gzip
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import usage_counts as usage  # noqa: E402

NOON = dt.datetime(2027, 1, 2, 12, tzinfo=dt.timezone.utc).timestamp()
DAY = 86400
CHROME = "Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36 Chrome/160.0.0.0 Mobile Safari/537.36"
APK = "/v1/releases/assets/7/OpenArc-Android-0.6.18-71-arm64.apk"


def line(uri, agent="OpenArc", at=NOON - 60, ip="203.0.113.5", status=200, host="api.openarcbrowser.app", method="GET"):
    return {"ts": at, "status": status, "request": {"client_ip": ip, "host": host, "method": method, "uri": uri,
                                                    "headers": {"User-Agent": [agent]}}}


class Classify(unittest.TestCase):
    def check(self, expected, *args, **named):
        self.assertEqual(usage.classify(line(*args, **named)), expected)

    def test_checks(self):
        self.check(("android", "check"), "/v1/releases?limit=20&channel=stable")
        self.check(("android", "check"), "/v1/releases?limit=20")
        self.check(("windows", "check"), "/v1/desktop/windows/stable.json")
        self.check(("linux", "check"), "/v1/desktop/linux/beta.json")
        self.check(("macos", "check"), "/appcast.xml?edition=chrome", "OpenArc/0.6.14 Sparkle/2.9.2")
        self.check(None, "/appcast.xml", "curl/8.24.0")
        self.check(None, "/v1/releases?limit=20", CHROME)

    def test_downloads(self):
        self.check(("android", "site"), APK, CHROME, status=302)
        self.check(("android", "update"), APK, status=302)
        for name, platform in (("OpenArc-Chrome-0.6.14-66-arm64.dmg", "macos"),
                               ("OpenArc-Windows-Chrome-0.6.14-66-x64-setup.exe", "windows"),
                               ("OpenArc-Linux-Chrome-0.6.14-66-x86_64.AppImage", "linux"),
                               ("openarc_0.6.14.66-1_amd64.deb", "linux")):
            self.check((platform, "site"), f"/downloads/{name}", CHROME, status=302)
        self.check(("macos", "update"), "/downloads/OpenArc-Chrome-arm64-66-63.delta", "OpenArc/0.6.12 Sparkle/2.9.2")
        self.check(("linux", "package"), "/linux/apt/dists/stable/InRelease", "Debian APT-HTTP/1.3 (2.8.3)")
        self.check(("linux", "package"), "/linux/flatpak/repo/summary.idx", "Flatpak 1.18.6")

    def test_left_out(self):
        self.check(None, "/downloads/OpenArc-Linux-0.6.14-66-SHA256SUMS", CHROME)
        self.check(None, APK, "Mozilla/5.0 (compatible; Googlebot/2.1)")
        self.check(None, APK, "curl/8.24.0")
        self.check(None, APK, CHROME, status=404)
        self.check(None, APK, CHROME, method="HEAD")
        self.check(None, APK, CHROME, host="openarcbrowser.app")


class Count(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.log = Path(temp.name) / "openarc.log"

    def write(self, *entries, path=None):
        path = path or self.log
        text = "".join(json.dumps(entry) + "\n" for entry in entries)
        path.write_bytes(gzip.compress(text.encode()) if path.suffix == ".gz" else text.encode())
        os.utime(path, (entries[-1]["ts"],) * 2)

    def rows(self, state):
        return {(row["day"], row["platform"]): row for row in csv.DictReader(io.StringIO(usage.table(state)))}

    def test_an_address_counts_once_a_day_across_runs(self):
        early = line(APK, CHROME, NOON - 3600)
        self.write(early)
        state = usage.count({}, self.log, NOON - 1800)
        self.write(early, line(APK, CHROME), line(APK, CHROME, ip="203.0.113.6"))
        state = usage.count(state, self.log, NOON)
        row = self.rows(state)["2027-01-02", "android"]
        self.assertEqual((row["site_addresses"], row["site_requests"], row["state"]), ("2", "3", "open"))
        again = usage.count(state, self.log, NOON + 60)
        self.assertEqual(usage.table(again), usage.table(state))

    def test_one_ipv6_network_is_one_address(self):
        self.write(*(line(APK, CHROME, ip=ip) for ip in ("2001:db8:1:2::1", "2001:db8:1:2:ffff::9", "2001:db8:1:3::1")))
        row = self.rows(usage.count({}, self.log, NOON))["2027-01-02", "android"]
        self.assertEqual(row["site_addresses"], "2")

    def test_a_closed_day_keeps_totals_alone(self):
        self.write(line(APK, CHROME))
        state = usage.count({}, self.log, NOON)
        self.assertNotIn("203.0.113.5", json.dumps(state))
        self.write(line(APK, CHROME), line(APK, CHROME, NOON + DAY - 60))
        state = usage.count(state, self.log, NOON + DAY)
        self.assertEqual(list(state["open"]), ["2027-01-03"])
        # The first day began before the counter did.
        self.assertEqual(self.rows(state)["2027-01-02", "android"]["state"], "partial")
        state = usage.count(state, self.log, NOON + 2 * DAY)
        row = self.rows(state)["2027-01-03", "android"]
        self.assertEqual((row["site_addresses"], row["state"]), ("1", "whole"))
        self.assertEqual({key for row in state["closed"] for key in row}, set(usage.FIELDS))

    def test_lines_the_log_dropped_make_the_days_partial(self):
        self.write(line(APK, CHROME))
        state = usage.count({}, self.log, NOON)
        self.write(line(APK, CHROME, NOON + 2 * DAY))
        state = usage.count(state, self.log, NOON + 4 * DAY)
        states = {day: row["state"] for (day, platform), row in self.rows(state).items() if platform == "linux"}
        self.assertEqual(states, {"2027-01-02": "partial", "2027-01-03": "partial", "2027-01-04": "partial",
                                  "2027-01-05": "whole", "2027-01-06": "open"})

    def test_a_part_rolled_right_after_a_run_is_no_gap(self):
        self.write(line(APK, CHROME, NOON - DAY))
        state = usage.count({}, self.log, NOON - DAY + 60)
        state = usage.count(state, self.log, NOON - 10)
        self.write(line(APK, CHROME, NOON - 30), path=self.log.parent / "openarc-2027-01-02T12-00-00.000-size.log")
        self.write(line(APK, CHROME, NOON))
        state = usage.count(state, self.log, NOON + 60)
        self.assertTrue(state["open"]["2027-01-02"]["whole"])

    def test_rolled_parts(self):
        folder = self.log.parent
        old = folder / "openarc-2027-01-02T09-00-00.000-size.log.gz"
        part = folder / "openarc-2027-01-02T11-00-00.000-size.log"
        self.write(line(APK, CHROME, NOON - 10000, ip="203.0.113.1"), path=old)
        self.write(line(APK, CHROME, NOON - 4000, ip="203.0.113.2"), path=part)
        # Half a compressed file beside the plain one is not read.
        Path(f"{part}.gz").write_bytes(b"\x1f\x8b")
        self.write(line(APK, CHROME, ip="203.0.113.3"))
        self.assertEqual(usage.log_files(self.log, NOON - 5000), [old, part, self.log])
        self.assertEqual(usage.log_files(self.log, NOON - 3000), [part, self.log])
        row = self.rows(usage.count({}, self.log, NOON))["2027-01-02", "android"]
        self.assertEqual(row["site_requests"], "3")


if __name__ == "__main__":
    unittest.main()
