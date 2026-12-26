"""Run the smoke-enabled GPUI executable in a disposable home and library."""

from contextlib import nullcontext
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from interop import check_notes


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
            "ffmpeg -v error -nostdin -f lavfi -i testsrc2=size=640x360:rate=25,"
            "drawbox=288:0:64:36:white:t=fill,drawbox=288:324:64:36:black:t=fill "
            "-f lavfi -i anullsrc=r=44100:cl=stereo -t 4 -c:a aac -c:v libx264 -preset ultrafast -g 25 -pix_fmt yuv420p"
        ).split()
        subprocess.run([*video, clip], env=env, check=True, timeout=30)
        env["FORGE3D_SMOKE_VIDEO_MARKERS"] = "1"
        output = subprocess.check_output(
            [sys.executable, Path(__file__).with_name("fixtures.py"), "--video", clip],
            env=env,
            encoding="utf-8",
            timeout=30,
        )
        root = Path(output.strip()).resolve(strict=True)
        if root.parent != home or not root.name.startswith("forge3d-gpui-"):
            raise RuntimeError("Expected a fresh library inside the temporary home")
        interop = nullcontext()
        if len(sys.argv) > 2:
            regular = Path(sys.argv[2]).resolve(strict=True)
            interop = check_notes(regular, root, env)
        with interop:
            config = home / ".config" / "forge3d" / "config.yaml"
            config.parent.mkdir(parents=True, exist_ok=True)
            config.write_text("root: [", encoding="utf-8")
            env["FORGE3D_SMOKE_CONFIG"] = "1"
            run = subprocess.run(
                [binary, "--root", root], cwd=home, env=env, encoding="utf-8",
                stdout=subprocess.PIPE, timeout=85,
            )
            print(run.stdout, end="")
            run.check_returncode()
            if "PASS invalid configuration, visible error and retry" not in run.stdout:
                raise RuntimeError("The GPUI window closed before the smoke test finished")


if __name__ == "__main__":
    main()
