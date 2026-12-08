#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

import argparse
import base64
import binascii
import hashlib
import html
import json
import re
import shutil
import struct
import urllib.parse
import zlib
from pathlib import Path


DEFAULT_CATALOG_REL = "https://respect.ustadmobile.com/ns/default-lesson-catalog"
OPEN_ACCESS_REL = "http://opds-spec.org/acquisition/open-access"


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def validate_origin(value):
    parsed = urllib.parse.urlparse(value)
    if parsed.scheme != "https" or not parsed.hostname or parsed.path not in {"", "/"}:
        raise ValueError("origin must be a root HTTPS origin")
    return value.rstrip("/")


def validate_fingerprint(value):
    compact = value.replace(":", "").upper()
    if not re.fullmatch(r"[0-9A-F]{64}", compact):
        raise ValueError("fingerprint must be one SHA-256 certificate fingerprint")
    return ":".join(compact[index : index + 2] for index in range(0, 64, 2))


def lesson_slug(filename):
    value = re.sub(r"[^a-z0-9]+", "-", Path(filename).stem.lower()).strip("-")
    if not value:
        raise ValueError(f"lesson filename has no usable slug: {filename}")
    return value


def load_lessons(model, model_path):
    source_root = (model_path.parent / model["lesson_source_root"]).resolve(strict=True)
    lessons = []
    for source in sorted(source_root.glob(model["lesson_filename_pattern"])):
        value = json.loads(source.read_text(encoding="utf-8"))
        if not isinstance(value, dict):
            raise ValueError(f"lesson is not a JSON object: {source.name}")
        title = value.get("title")
        source_identifier = value.get("song_id")
        if not isinstance(title, str) or not title.strip():
            raise ValueError(f"lesson has no title: {source.name}")
        if not isinstance(source_identifier, str) or not source_identifier.strip():
            raise ValueError(f"lesson has no source identifier: {source.name}")
        body = source.read_bytes()
        slug = lesson_slug(source.name)
        lessons.append(
            {
                "filename": source.name,
                "source": source,
                "source_identifier": source_identifier,
                "title": title.strip(),
                "slug": slug,
                "identifier": f"{model['lesson_identifier_root'].rstrip('/')}/{slug}",
                "sha256": hashlib.sha256(body).hexdigest(),
            }
        )
    if not lessons:
        raise ValueError("the production lesson source contains no lessons")
    for field in ("filename", "source_identifier", "slug", "identifier"):
        values = [lesson[field] for lesson in lessons]
        if len(values) != len(set(values)):
            raise ValueError(f"lesson inventory has duplicate {field}")
    return lessons


def png_chunk(kind, data):
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", binascii.crc32(kind + data) & 0xFFFFFFFF)
    )


def cover_png(title):
    width = height = 512
    title_digest = hashlib.sha256(title.encode("utf-8")).digest()
    background = (23, 26, 22)
    gold = (185, 168, 96)
    blue = (158, 215, 255)
    foreground = (244, 240, 222)
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            color = background
            if (x - 92) ** 2 + (y - 150) ** 2 <= 44 ** 2:
                color = gold
            elif (x - 92) ** 2 + (y - 360) ** 2 <= 44 ** 2:
                color = blue
            elif 136 <= x <= 460 and (
                143 <= y <= 157 or 353 <= y <= 367
            ):
                color = foreground
            else:
                bar = (x - 64) // 48
                if 0 <= bar < 8:
                    bar_height = 40 + title_digest[bar] % 110
                    if 420 - bar_height <= y <= 420 and x % 48 < 30:
                        color = (
                            70 + title_digest[bar] % 120,
                            70 + title_digest[bar + 8] % 120,
                            70 + title_digest[bar + 16] % 120,
                        )
            rows.extend(color)
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    title_text = b"Title\x00" + title.encode("utf-8")
    return (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", header)
        + png_chunk(b"tEXt", title_text)
        + png_chunk(b"IDAT", zlib.compress(bytes(rows), level=9))
        + png_chunk(b"IEND", b"")
    )


def integrity_sha256(path):
    digest = hashlib.sha256(path.read_bytes()).digest()
    return "sha256-" + base64.b64encode(digest).decode("ascii")


def launch_html(title, publication_href):
    escaped_title = html.escape(title)
    escaped_href = html.escape(publication_href, quote=True)
    return f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <link rel="publication" type="application/webpub+json" href="{escaped_href}">
  <title>{escaped_title} — MeloPresto™ Jammer</title>
</head>
<body>
  <main>
    <h1>{escaped_title}</h1>
    <p>This acquisition downloads and opens the selected lesson in MeloPresto™ Jammer.</p>
  </main>
</body>
</html>
"""


def generate(model_path, origin, fingerprint, output):
    model_path = model_path.resolve(strict=True)
    model = json.loads(model_path.read_text(encoding="utf-8"))
    lessons = load_lessons(model, model_path)
    origin = validate_origin(origin)
    fingerprint = validate_fingerprint(fingerprint)
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    first = lessons[0]
    descriptor = {
        "metadata": {
            "identifier": model["descriptor_identifier"],
            "title": {"en": model["title"]},
        },
        "links": [
            {
                "rel": [OPEN_ACCESS_REL],
                "href": f"{origin}{model['launch_path_prefix']}{first['slug']}",
                "type": "text/html",
            },
            {
                "rel": [DEFAULT_CATALOG_REL],
                "href": f"{origin}/melopresto-jammer/catalog.json",
                "type": "application/opds+json",
            },
        ],
        "images": [
            {
                "href": f"{origin}/melopresto-jammer/lessons/{first['slug']}/cover.png",
                "type": "image/png",
            }
        ],
    }
    publications = []
    inventory = []
    for lesson in lessons:
        lesson_root = output / "melopresto-jammer" / "lessons" / lesson["slug"]
        launch_path = output / "melopresto-jammer" / "launch" / lesson["slug"]
        launch_href = f"launch/{lesson['slug']}"
        native_href = f"lessons/{lesson['slug']}/{lesson['filename']}"
        cover_href = f"lessons/{lesson['slug']}/cover.png"
        publication_href = f"lessons/{lesson['slug']}/publication.json"
        lesson_integrity = integrity_sha256(lesson["source"])
        publication = {
            "metadata": {
                "identifier": lesson["identifier"],
                "title": {"en": lesson["title"]},
            },
            "links": [
                {
                    "rel": ["self"],
                    "href": "publication.json",
                    "type": "application/webpub+json",
                },
                {
                    "rel": [OPEN_ACCESS_REL],
                    "href": f"../../launch/{lesson['slug']}",
                    "type": "text/html",
                }
            ],
            "readingOrder": [
                {
                    "href": f"../../launch/{lesson['slug']}",
                    "type": "text/html",
                }
            ],
            "resources": [
                {
                    "href": lesson["filename"],
                    "type": model["lesson_media_type"],
                    "integrity": lesson_integrity,
                },
                {
                    "href": "cover.png",
                    "type": "image/png",
                    "rel": ["cover"],
                },
            ],
        }
        publications.append(
            {
                "metadata": publication["metadata"],
                "links": [
                    {
                        "rel": ["self"],
                        "href": publication_href,
                        "type": "application/webpub+json",
                    },
                    {
                        "rel": [OPEN_ACCESS_REL],
                        "href": launch_href,
                        "type": "text/html",
                    }
                ],
                "images": [{"href": cover_href, "type": "image/png"}],
                "resources": [
                    {
                        "href": publication_href,
                        "type": "application/webpub+json",
                    },
                    {
                        "href": native_href,
                        "type": model["lesson_media_type"],
                        "integrity": lesson_integrity,
                    },
                ],
            }
        )
        write_json(lesson_root / "publication.json", publication)
        shutil.copyfile(lesson["source"], lesson_root / lesson["filename"])
        (lesson_root / "cover.png").write_bytes(
            cover_png(lesson["title"])
        )
        launch_path.parent.mkdir(parents=True, exist_ok=True)
        launch_path.write_text(
            launch_html(
                lesson["title"],
                f"../lessons/{lesson['slug']}/publication.json",
            ),
            encoding="utf-8",
        )
        inventory.append(
            {
                "filename": lesson["filename"],
                "source_identifier": lesson["source_identifier"],
                "title": lesson["title"],
                "slug": lesson["slug"],
                "publication_identifier": lesson["identifier"],
                "sha256": lesson["sha256"],
            }
        )
    catalog = {
        "metadata": {"title": f"{model['title']} lesson catalog"},
        "links": [
            {"rel": ["self"], "href": "catalog.json", "type": "application/opds+json"}
        ],
        "publications": publications,
    }
    assetlinks = [
        {
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": model["application_id"],
                "sha256_cert_fingerprints": [fingerprint],
            },
        }
    ]
    write_json(output / "melopresto-jammer" / "descriptor.json", descriptor)
    write_json(output / "melopresto-jammer" / "catalog.json", catalog)
    write_json(output / "melopresto-jammer" / "lesson-inventory.json", inventory)
    write_json(output / ".well-known" / "assetlinks.json", assetlinks)
    return descriptor


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", type=Path, default=Path(__file__).with_name("model.json"))
    parser.add_argument("--origin", required=True)
    parser.add_argument("--fingerprint", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    generate(args.model, args.origin, args.fingerprint, args.output)


if __name__ == "__main__":
    main()
