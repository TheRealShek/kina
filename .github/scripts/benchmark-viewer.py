"""Run with python3 .github/scripts/benchmark-viewer.py after cargo build --release --locked.

Set WLR_RENDER_DRM_DEVICE to a render node for GPU testing, otherwise Pixman is used.
Linux, Sway, grim, D-Bus, ImageMagick and FFmpeg with libx264 are needed.
Times include command and screenshot overhead. The filesystem cache stays warm.
Set TMPDIR to choose the fixture filesystem. PSS covers Kina and its children.
CPU and DRM render time cover Kina only, excluding the compositor and decoder helpers.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

KINA = Path("target/release/kina").resolve()
APP = "io.github.TheRealShek.Kina"
RED, GREEN = (255, 0, 0), (0, 255, 0)


def run(*args, timeout=10):
    return subprocess.check_output(args, timeout=timeout)


@contextmanager
def process(*args, **kwargs):
    child = subprocess.Popen(args, **kwargs)
    try:
        yield child
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


@contextmanager
def desktop(root):
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SWAYSOCK",
                 "HYPRLAND_INSTANCE_SIGNATURE", "DBUS_SESSION_BUS_ADDRESS", "G_MESSAGES_DEBUG",
                 "VDPAU_DRIVER"):
        os.environ.pop(name, None)
    for name in list(os.environ):
        if name.startswith(("GSK_", "GTK_", "GDK_", "GST_", "LIBVA_")):
            del os.environ[name]
    os.environ.update(XDG_RUNTIME_DIR=str(root), XDG_CONFIG_HOME=str(root),
                      XDG_CACHE_HOME=str(root / "cache"), XDG_DATA_HOME=str(root / "data"),
                      XDG_STATE_HOME=str(root / "state"), HOME=str(root),
                      XDG_CURRENT_DESKTOP="sway", XDG_SESSION_TYPE="wayland", GDK_BACKEND="wayland",
                      WLR_BACKENDS="headless", WLR_RENDERER="gles2" if os.getenv("WLR_RENDER_DRM_DEVICE") else "pixman",
                      GTK_A11Y="none", KINA_LOG="1")
    config = root / "sway.conf"
    config.write_text("output HEADLESS-1 mode 1600x900\nxwayland disable\n")
    with process("sway", "-c", config):
        for _ in range(100):
            sockets = list(root.glob("wayland-*"))
            if any(path.is_socket() for path in sockets):
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("private Wayland session did not start")
        os.environ["WAYLAND_DISPLAY"] = next(p.name for p in sockets if p.is_socket())
        report("desktop", renderer=os.environ["WLR_RENDERER"], device=os.getenv("WLR_RENDER_DRM_DEVICE"))
        with process("dbus-daemon", "--session", "--nofork", "--print-address=1",
                     stdout=subprocess.PIPE) as bus:
            address = bus.stdout.readline().decode().strip()
            bus.stdout.close()
            if not address:
                raise RuntimeError("private session bus did not start")
            os.environ["DBUS_SESSION_BUS_ADDRESS"] = address
            yield


def action(name):
    run("gdbus", "call", "--session", "--dest", APP, "--object-path",
        "/io/github/TheRealShek/Kina/window/1", "--method", "org.gtk.Actions.Activate",
        name, "[]", "{}")


def visible(start, expected, point="800,450", limit=6, tolerance=15):
    pixel = b""
    while time.monotonic() - start < limit:
        capture = run("grim", "-g", f"{point} 1x1", "-t", "ppm", "-")
        if capture[:-3] != b"P6\n1 1\n255\n":
            raise RuntimeError("expected a single RGB pixel from grim")
        pixel = capture[-3:]
        if max(abs(a - b) for a, b in zip(pixel, expected, strict=True)) < tolerance:
            return round(1000 * (time.monotonic() - start), 1)
    raise RuntimeError(f"expected {expected}, last pixel {tuple(pixel)}")


def pss(pid):
    base = Path(f"/proc/{pid}")
    try:
        lines = (base / "smaps_rollup").read_text().splitlines()
        total = next(int(line.split()[1]) for line in lines if line.startswith("Pss:"))
        children = set()
        for path in (base / "task").glob("*/children"):
            try:
                children.update(path.read_text().split())
            except (FileNotFoundError, ProcessLookupError):
                pass
        return total + sum(pss(child) for child in children)
    except (FileNotFoundError, ProcessLookupError):
        return 0


def render_ns(pid):
    clients = {}
    for path in Path(f"/proc/{pid}/fdinfo").iterdir():
        try:
            info = path.read_text()
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
        client = re.search(r"drm-client-id:\s+(\d+)", info)
        engine = re.search(r"drm-engine-render:\s+(\d+) ns", info)
        if client and engine:
            clients[client[1]] = int(engine[1])
    return sum(clients.values()) if clients else None


def usage(pid, seconds):
    def ticks():
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        return int(fields[11]) + int(fields[12])

    gpu = render_ns(pid)
    start, before = time.monotonic(), ticks()
    time.sleep(seconds)
    elapsed = time.monotonic() - start
    cpu = (ticks() - before) / os.sysconf("SC_CLK_TCK") / elapsed
    after = render_ns(pid)
    render = None
    if gpu is not None and after is not None and after >= gpu:
        render = round((after - gpu) / 1e7 / elapsed, 2)
    return dict(render_pct=render,
                cpu_pct=round(cpu * 100, 1), tree_mib=round(pss(pid) / 1024, 1))


@contextmanager
def viewer(root, path, budget=256, trace=False, video=False):
    (root / "kina").mkdir(exist_ok=True)
    (root / "kina/kina.conf").write_text(f"cache-budget-mb = {budget}\n")
    log = root / "viewer.log"
    env = os.environ.copy()
    if trace:
        env.update(GST_DEBUG="basesink:5", GST_DEBUG_NO_COLOR="1")
    with log.open("wb") as output:
        start = time.monotonic()
        with process(KINA, path, stderr=output, env=env) as child:
            try:
                first = visible(start, RED, tolerance=55 if video else 15)
                if "config: loaded" not in log.read_text(errors="replace"):
                    raise RuntimeError("benchmark configuration was not loaded")
                yield child.pid, first, log
                action("close")
                if child.wait(timeout=5):
                    raise RuntimeError("Kina exited abnormally")
            except Exception:
                print(log.read_text(errors="replace")[-1500:], file=sys.stderr)
                raise
    visible(time.monotonic(), (0, 0, 0))


def fixtures(root):
    photos = root / "photos"
    photos.mkdir()
    for index, color in enumerate(("red", "lime")):
        run("magick", "-size", "4000x3000", "gradient:navy-gold", "-seed", "9",
            "-attenuate", "0.12", "+noise", "Gaussian",
            "-fill", "blue", "-draw", "rectangle 2701,1200 3500,1800", "-fill", color, "-draw",
            "rectangle 1300,800 2700,2200", "-quality", "90", photos / f"{index:02}.jpg",
            timeout=60)
    for index in range(2, 12):
        (photos / f"{index:02}.jpg").write_bytes((photos / f"0{index % 2}.jpg").read_bytes())
    single = root / "single"
    single.mkdir()
    photo = single / "00.jpg"
    photo.write_bytes((photos / "00.jpg").read_bytes())
    return photos, photo


def report(case, **values):
    print(json.dumps(dict(case=case, **values)), flush=True)


def navigate(root, photos, photo, budget):
    with viewer(root, photos / "00.jpg", budget) as (pid, first, log):
        time.sleep(0.6)
        hits, misses, memory = [], [], []
        steps = [("next", i) for i in range(1, 12)] + [("prev", i) for i in range(10, -1, -1)]
        for command, index in steps:
            offset = log.stat().st_size
            start = time.monotonic()
            action(command)
            elapsed = visible(start, GREEN if index % 2 else RED)
            with log.open("rb") as trace:
                trace.seek(offset)
                cached = f"/{index:02}.jpg (cache hit)".encode() in trace.read()
            (hits if cached else misses).append(elapsed)
            time.sleep(0.12)
            memory.append(round(pss(pid) / 1024, 1))
        settled = usage(pid, 1)
        start = time.monotonic()
        action("last")
        jump = visible(start, GREEN)
        start = time.monotonic()
        run(KINA, photo)
        visible(start, RED)
        time.sleep(1)
        report("browse", budget_mib=budget, first_ms=first, hits_ms=hits, misses_ms=misses,
               jump_ms=jump, sampled_max_mib=max(memory), settled=settled, reopened_mib=round(pss(pid) / 1024, 1))


def images(root, photos, photo):
    for _ in range(5):
        with viewer(root, photo) as (pid, first, _):
            time.sleep(2.5)
            idle = usage(pid, 1)
            start = time.monotonic()
            action("zoom-actual")
            zoom = visible(start, RED, "1150,450")
            visible(time.monotonic(), RED, "1470,450")
            start = time.monotonic()
            action("right")
            pan = visible(start, (0, 0, 255), "1470,450")
            action("zoom-fit")
            visible(time.monotonic(), (0, 0, 255), "1150,450")
            report("single", first_ms=first, zoom_ms=zoom, pan_ms=pan, **idle)

    for extension in ("jpg", "png", "webp", "avif", "gif", "svg"):
        folder = root / extension
        folder.mkdir()
        target = folder / f"test.{extension}"
        if extension == "jpg":
            target.write_bytes((photos / "01.jpg").read_bytes())
        elif extension == "gif":
            run("magick", "-delay", "40", "-size", "1600x1200", "xc:lime", "xc:red",
                "-loop", "0", target, timeout=60)
        elif extension == "svg":
            target.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1200">'
                              '<rect width="100%" height="100%" fill="lime"/></svg>')
        else:
            run("magick", photos / "01.jpg", "-resize", "1600x1200", target, timeout=60)
        with viewer(root, photo) as (pid, _, _):
            start = time.monotonic()
            run(KINA, target)
            elapsed = visible(start, GREEN)
            if extension == "gif":
                visible(time.monotonic(), RED, limit=2)
            time.sleep(0.4)
            report(extension, warm_open_ms=elapsed, tree_mib=round(pss(pid) / 1024, 1))


def large_folder(root, photos):
    folder = root / "large"
    folder.mkdir()
    for index in range(20_000):
        os.link(photos / f"0{index % 2}.jpg", folder / f"{index:05}.jpg")
    with viewer(root, folder / "00000.jpg") as (pid, first, log):
        time.sleep(0.5)
        if "with 20000 media files" not in log.read_text(errors="replace"):
            raise RuntimeError("incomplete large folder scan")
        start = time.monotonic()
        action("last")
        report("large", first_ms=first, last_ms=visible(start, GREEN), **usage(pid, 1))


def video(root, size):
    path = root / f"{size}.mp4"
    box = "drawbox=x=iw/3:y=ih/3:w=iw/3:h=ih/3:t=fill:c="
    run("ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
        f"testsrc2=size={size}:rate=30,{box}red,{box}lime:enable=gte(t\\,9)",
        "-t", "18", "-c:v", "libx264", "-threads", "4", "-g", "30",
        "-preset", "ultrafast", path, timeout=120)
    with viewer(root, path, video=True) as (pid, first, log):
        playing = usage(pid, 3)
        start = time.monotonic()
        action("seek-forward")
        seek = visible(start, GREEN, limit=2, tolerance=55)
        time.sleep(1)
        action("play-pause")
        time.sleep(2.5)
        paused = usage(pid, 1)
        decoders = re.findall(r"selected decoder (.*)", log.read_text(errors="replace"))
        report(size, first_ms=first, seek_ms=seek, playing=playing, paused=paused, decoders=decoders)

    # Keep verbose sink logging out of latency and CPU measurements.
    with viewer(root, path, video=True, trace=True) as (_, _, log):
        marker = b"> rendering object"
        before = log.read_bytes().count(marker)
        time.sleep(3)
        frames = log.read_bytes().count(marker) - before
        action("play-pause")
        time.sleep(2.5)
        before = log.read_bytes().count(marker)
        time.sleep(1)
        if log.read_bytes().count(marker) != before:
            raise RuntimeError("video continued rendering while paused")

    stats = re.findall(r"gtk4paintablesink\d+>.*rendered: (\d+), dropped: (\d+)",
                       log.read_text(errors="replace"))
    report(f"{size}-trace", render_calls_3s=frames, rendered_dropped=stats)
    if frames < 3 or not stats:
        raise RuntimeError("missing playback or sink statistics")


if __name__ == "__main__":
    for tool in (KINA, "sway", "grim", "dbus-daemon", "gdbus", "magick", "ffmpeg"):
        if not shutil.which(str(tool)):
            sys.exit(f"Missing executable: {tool}")
    with tempfile.TemporaryDirectory(prefix="kina-bench-") as temp, patch.dict(os.environ):
        directory = Path(temp)
        photos, photo = fixtures(directory)
        with desktop(directory):
            images(directory, photos, photo)
            for budget in (64, 128, 256, 512):
                navigate(directory, photos, photo, budget)
            large_folder(directory, photos)
            for size in ("1920x1080", "3840x2160"):
                video(directory, size)
