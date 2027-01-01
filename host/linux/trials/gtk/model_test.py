"""Load, replace and clear the model of a game from its page, over HTTPS and on X11."""
import http.server
import json
import os
import ssl
import struct
import subprocess
import tempfile
import threading
from pathlib import Path

from Xlib import X, display
from desktop_test import close, find, interaction, spi, until
from focus import give_focus


def triangle(clip=None):
    """A white triangle up and right of the origin. `clip` names an animation of one second."""
    data = struct.pack("<9f", 0, 0, 0, 1, 0, 0, 0, 1, 0) + struct.pack("<9f", *[0, 0, 1] * 3)
    views = [(0, 36), (36, 36)]
    accessors = [{"bufferView": view, "componentType": 5126, "count": 3, "type": "VEC3"}
                 for view in (0, 1)]
    document = {
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}}]}],
    }
    if clip:
        views += [(72, 8), (80, 24)]
        data += struct.pack("<2f", 0, 1) + struct.pack("<6f", 0, 0, 0, 0.1, 0, 0)
        accessors += [
            {"bufferView": 2, "componentType": 5126, "count": 2, "type": "SCALAR",
             "min": [0], "max": [1]},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "VEC3"},
        ]
        document["animations"] = [{
            "name": clip, "samplers": [{"input": 2, "output": 3}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}],
        }]
    document.update(
        buffers=[{"byteLength": len(data)}], accessors=accessors,
        bufferViews=[{"buffer": 0, "byteOffset": at, "byteLength": size} for at, size in views])
    text = json.dumps(document).encode()
    text += b" " * (-len(text) % 4)
    header = struct.pack("<4s3I4s", b"glTF", 2, 28 + len(text) + len(data), len(text), b"JSON")
    return header + text + struct.pack("<I4s", len(data), b"BIN\0") + data


def certificate(root):
    """A certificate for localhost, and the authority to trust for it."""
    def openssl(*arguments):
        subprocess.run(["openssl", *arguments], cwd=root, check=True, capture_output=True, timeout=10)

    key = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
    openssl("req", "-x509", *key, "-keyout", "ca.key", "-out", "ca.pem", "-days", "2",
            "-subj", "/CN=Model test")
    openssl("req", *key, "-keyout", "site.key", "-out", "site.csr", "-subj", "/CN=localhost")
    (root / "site.ext").write_text(
        "subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n")
    openssl("x509", "-req", "-in", "site.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
            "-CAcreateserial", "-days", "2", "-extfile", "site.ext", "-out", "site.pem")


def serve(root, asked, release):
    class Files(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            asked.append(self.path)
            if self.path == "/stalled.model":
                release.wait(60)
                return
            file = root / self.path[1:]
            found = file.suffix == ".model" and file.is_file()
            body = file.read_bytes() if found else b""
            self.send_response(200 if found else 404)
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Files)
    server.daemon_threads = True
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(root / "site.pem", root / "site.key")
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def exercise(executable, convert, arguments):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        certificate(root)
        for name, clip in (("still", None), ("moving", "Walk")):
            (root / f"{name}.glb").write_bytes(triangle(clip))
        subprocess.run([convert, root / "still.glb", root / "moving.glb"], check=True, timeout=30)
        (root / "damaged.model").write_bytes((root / "still.model").read_bytes()[:200])
        asked, release = [], threading.Event()
        server = serve(root, asked, release)
        site = f"https://localhost:{server.server_port}"
        env = dict(os.environ, GDK_BACKEND="x11", GSK_RENDERER="cairo", XDG_DATA_HOME=directory,
                   SSL_CERT_FILE=str(root / "ca.pem"))
        connection = display.Display()
        try:
            with subprocess.Popen([executable, *arguments], env=env) as app:
                try:
                    drive(app, connection, site, asked)
                finally:
                    if app.poll() is None:
                        app.terminate()
        finally:
            release.set()
            server.shutdown()
            connection.close()
    print("preview", *arguments, "passed", flush=True)


def drive(app, connection, site, asked):
    get, click, send = interaction(app)

    def window():
        return subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--pid", str(app.pid), "--name", "."],
            capture_output=True, text=True, timeout=5).stdout.strip()

    identifier = until(app, "visible window", window)
    give_focus(identifier)
    send("windowsize", identifier, 640, 720)

    def lit():
        """The lit pixels inside the border and above the controls, where only the model draws."""
        game = connection.create_resource_object("window", int(identifier))
        pixels = game.get_image(20, 70, 600, 320, X.ZPixmap, 0xFFFFFF).data
        return sum(min(pixel) > 100 for pixel in zip(pixels[0::4], pixels[1::4], pixels[2::4]))

    def load(name):
        click(get("Model address"))
        send("key", "ctrl+a")
        send("type", "--delay", 1, f"{site}/{name}.model")
        click(get("Preview"))

    def loaded():
        # A cold driver compiles pipelines for the first moving and the first still model.
        until(app, "Loaded", lambda: find(spi.Registry.getDesktop(0), "Loaded"), timeout=30)

    def gone(name):
        until(app, f"no {name}", lambda: find(spi.Registry.getDesktop(0), name) is None)

    get("Empty")
    until(app, "empty stage", lambda: lit() == 0)
    load("moving")
    loaded()
    get("Walk, 1.00 s")
    shown = lit()
    assert shown > 500, shown

    load("missing")
    get("The server did not return a model (HTTP 404).")
    assert lit() == shown
    load("damaged")
    until(app, "damaged file", lambda: "/damaged.model" in asked)
    gone("Loading…")
    gone("Loaded")
    gone("Empty")
    assert lit() == shown

    # A second load for the place takes over from one that still waits for its server.
    load("stalled")
    get("Loading…")
    until(app, "stalled request", lambda: "/stalled.model" in asked)
    load("still")
    loaded()
    gone("Walk, 1.00 s")
    assert lit() == shown

    load("stalled")
    get("Loading…")
    click(get("Clear"))
    get("Empty")
    assert lit() == 0
    load("stalled")
    get("Loading…")
    close(app, connection, identifier)
