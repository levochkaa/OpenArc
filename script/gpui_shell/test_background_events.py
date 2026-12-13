import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import parity


class BackgroundEvents(unittest.TestCase):
    def test_replaced_log_of_the_same_size_does_not_hide_a_request(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(parity, "_LOG_READ", {}):
            with patch.object(parity, "WORK", Path(tmp)):
                path = Path(tmp) / "appkit.log"
                path.write_text("parity-background: old request\n")
                self.assertEqual(parity.background_notes(), ["appkit: parity-background: old request"])
                other = Path(tmp) / "replacement"
                other.write_text("parity-background: new request\n")
                other.replace(path)
                self.assertEqual(parity.background_notes(), ["appkit: parity-background: new request"])
                with path.open("a") as file:
                    file.write("parity-background: activation request stopped\n")
                self.assertEqual(parity.background_notes(), ["appkit: parity-background: activation request stopped"])


if __name__ == "__main__":
    unittest.main()
