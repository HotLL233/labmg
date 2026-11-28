"""Standard-library check for one-time secret generation; never touches the real .env."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


class InitEnvTest(unittest.TestCase):
    def test_generates_private_nondefault_secrets_and_refuses_overwrite(self):
        with tempfile.TemporaryDirectory(prefix="labos-env-test-") as directory:
            root = Path(directory)
            scripts = root / "scripts"
            scripts.mkdir()
            target = scripts / "init_env.py"
            shutil.copyfile(Path(__file__).with_name("init_env.py"), target)
            subprocess.run([sys.executable, str(target)], check=True, capture_output=True)
            env = root / ".env"
            original = env.read_bytes()
            values = dict(line.split("=", 1) for line in original.decode().splitlines())
            keys = [key for key in values if key.endswith("PASSWORD") or key.endswith("SECRET")]
            self.assertEqual(len(keys), 5)
            self.assertEqual(len({values[key] for key in keys}), 5)
            self.assertGreaterEqual(len(values["LABOS_TOKEN_SECRET"]), 32)
            self.assertGreaterEqual(len(values["LABOS_ADMIN_PASSWORD"]), 12)
            self.assertLessEqual(len(values["LABOS_ADMIN_PASSWORD"].encode()), 72)
            retry = subprocess.run([sys.executable, str(target)], capture_output=True)
            self.assertNotEqual(retry.returncode, 0)
            self.assertEqual(env.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()
