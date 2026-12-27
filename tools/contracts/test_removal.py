"""C4: a handler no declaration names reaches no router, method list or MCP tool."""
import unittest

from probes import probed, reaches_every_surface


class Removal(unittest.TestCase):
    def test_c4_an_undeclared_handler_reaches_no_surface(self):
        with probed("removal") as (checkout, run):
            for name in ("methods.ts", "contract.ts"):
                self.assertNotIn('"project.contractProbe', (checkout / "packages/contracts/generated" / name).read_text())
            reaches_every_surface(run, C4_REMOVED="1")


if __name__ == "__main__":
    unittest.main()
