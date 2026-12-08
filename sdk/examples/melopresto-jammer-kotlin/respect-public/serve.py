#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

import argparse
import hashlib
import http.server
import ssl
from pathlib import Path


class RespectHandler(http.server.SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    current_etag = None

    def end_headers(self):
        if self.current_etag is not None:
            self.send_header("ETag", self.current_etag)
        self.send_header("Cache-Control", "public, max-age=0, no-transform")
        self.send_header("Content-Encoding", "identity")
        super().end_headers()

    def guess_type(self, path):
        if path.endswith("descriptor.json"):
            return "application/opds-publication+json"
        if path.endswith("catalog.json"):
            return "application/opds+json"
        if path.endswith("publication.json"):
            return "application/webpub+json"
        if "/melopresto-jammer/launch/" in path:
            return "text/html"
        if path.endswith(".melosong"):
            return "application/vnd.jims.jimsong+json"
        return super().guess_type(path)

    def send_head(self):
        self.current_etag = None
        path = Path(self.translate_path(self.path))
        if not path.is_file():
            return super().send_head()
        etag = '"' + hashlib.sha256(path.read_bytes()).hexdigest() + '"'
        self.current_etag = etag
        if self.headers.get("If-None-Match") == etag:
            self.send_response(304)
            self.end_headers()
            return None
        return super().send_head()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--bind", default="127.0.0.1")
    parser.add_argument("--certfile", type=Path)
    parser.add_argument("--keyfile", type=Path)
    args = parser.parse_args()
    if (args.certfile is None) != (args.keyfile is None):
        parser.error("--certfile and --keyfile must be supplied together")
    handler = lambda *values, **kwargs: RespectHandler(
        *values,
        directory=str(args.directory),
        **kwargs,
    )
    server = http.server.ThreadingHTTPServer((args.bind, args.port), handler)
    if args.certfile is not None:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(args.certfile, args.keyfile)
        server.socket = context.wrap_socket(server.socket, server_side=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
