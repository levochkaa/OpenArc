"""The profile check needs its positive control and must distinguish lookup failure from an empty registry."""

import unittest
from unittest.mock import Mock

from checks import EXTENSION_NAME, profile_extension_steps


class ProfileExtensions(unittest.TestCase):
    def run_checks(self, primary, secondary):
        driver = Mock()
        driver.command.side_effect = [primary, secondary, primary]
        make_profile = Mock()
        for _, step, _ in profile_extension_steps(driver, make_profile):
            step()
        make_profile.assert_called_once_with()

    def test_separate_registries(self):
        self.run_checks(f"id {EXTENSION_NAME} false", "absent")

    def test_primary_must_have_the_fixture(self):
        with self.assertRaisesRegex(RuntimeError, "primary"):
            self.run_checks("", "absent")

    def test_fallback_and_lookup_failure_are_both_errors(self):
        for value in ["installed", "error: no registry"]:
            with self.subTest(value=value), self.assertRaisesRegex(RuntimeError, "Profile 1"):
                self.run_checks(f"id {EXTENSION_NAME} false", value)
