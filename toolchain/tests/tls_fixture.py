"""TLS for a fixture bound to the IPv4 loopback address."""
import ssl
import subprocess

# No service listens on TCP port 1, and only an administrator can start one there.
REFUSED_ORIGIN = "https://127.0.0.1:1"


def configure_tls(server, root):
    ca_key, ca_cert = root / "tls-ca-key.pem", root / "tls-ca.pem"
    key, cert, csr = root / "tls-key.pem", root / "tls-cert.pem", root / "tls-leaf.csr"
    ext = root / "tls-leaf.ext"
    if not ca_cert.exists():
        subprocess.run([
            "openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
            "-nodes", "-keyout", ca_key, "-out", ca_cert, "-days", "1", "-subj", "/CN=fixture-ca",
            "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign",
        ], capture_output=True, check=True, timeout=10)
        ext.write_text(
            "basicConstraints=critical,CA:FALSE\n"
            "keyUsage=critical,digitalSignature\n"
            "extendedKeyUsage=serverAuth\n"
            "subjectAltName=IP:127.0.0.1\n"
        )
        subprocess.run([
            "openssl", "req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
            "-nodes", "-keyout", key, "-out", csr, "-subj", "/CN=127.0.0.1",
        ], capture_output=True, check=True, timeout=10)
        subprocess.run([
            "openssl", "x509", "-req", "-in", csr, "-CA", ca_cert, "-CAkey", ca_key,
            "-CAcreateserial", "-out", cert, "-days", "1", "-extfile", ext,
        ], capture_output=True, check=True, timeout=10)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    return ca_cert
