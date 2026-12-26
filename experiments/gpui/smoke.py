"""Run the smoke-enabled GPUI executable in a disposable home and library."""

import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


def main():
    binary = Path(sys.argv[1])
    if os.name == "nt":
        binary = binary.with_suffix(".exe")
    binary = binary.resolve(strict=True)
    with TemporaryDirectory(prefix="forge3d-smoke-") as tmp:
        home = Path(tmp).resolve()
        env = os.environ.copy()
        for key in ("HOME", "USERPROFILE", "CFFIXED_USER_HOME", "TMPDIR", "TEMP", "TMP"):
            env[key] = str(home)
        env["PYTHONIOENCODING"] = "utf-8"
        clip = home / "print.mp4"
        video = (
            "ffmpeg -v error -nostdin -f lavfi -i testsrc2=size=640x360:rate=25 "
            "-t 4 -an -c:v libx264 -preset ultrafast -g 25 -pix_fmt yuv420p"
        ).split()
        subprocess.run([*video, clip], env=env, check=True, timeout=30)
        output = subprocess.check_output(
            [sys.executable, Path(__file__).with_name("fixtures.py"), "--video", clip],
            env=env,
            encoding="utf-8",
            timeout=30,
        )
        root = Path(output.strip()).resolve(strict=True)
        if root.parent != home or not root.name.startswith("forge3d-gpui-"):
            raise RuntimeError("Expected a fresh library inside the temporary home")
        log = subprocess.check_output(
            [binary, "--root", root],
            cwd=home,
            env=env,
            encoding="utf-8",
            timeout=60,
        )
        print(log, end="")
        if "PASS filament gallery and individual spools" not in log:
            raise RuntimeError("The GPUI window closed before the smoke test finished")


if __name__ == "__main__":
    main()
