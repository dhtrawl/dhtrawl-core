import contextlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from routes import try_routes


class RoutingTest(unittest.TestCase):
    def test_fallback_and_cache(self):
        attempts = []

        @contextlib.contextmanager
        def connect(_, route):
            attempts.append(route["name"])
            if route["name"] == "direct":
                raise subprocess.CalledProcessError(255, ["ssh"])
            yield ["ssh"]

        with tempfile.TemporaryDirectory() as folder, patch("routes.connection", connect):
            cfg = dict(backup=folder + "/private", routes=[{"name":"direct"}, {"name":"proxy"}])
            try_routes(cfg, lambda _: None)
            try_routes(cfg, lambda _: None)
            self.assertEqual(attempts, ["direct", "proxy", "proxy"])
            self.assertEqual(json.loads((Path(folder)/"route.json").read_text())["last"], "proxy")
            with self.assertRaises(subprocess.CalledProcessError):
                try_routes(cfg, lambda _: subprocess.run(["false"], check=True))
            self.assertEqual(attempts[-2:], ["proxy", "proxy"])
