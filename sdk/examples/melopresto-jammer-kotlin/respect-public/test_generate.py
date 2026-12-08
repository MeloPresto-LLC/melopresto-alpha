# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

import base64
import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).parent
SPEC = importlib.util.spec_from_file_location("respect_public_generate", ROOT / "generate.py")
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)
FINGERPRINT = "AA:" * 31 + "AA"
SERVER_SPEC = importlib.util.spec_from_file_location("respect_public_serve", ROOT / "serve.py")
SERVER = importlib.util.module_from_spec(SERVER_SPEC)
SERVER_SPEC.loader.exec_module(SERVER)


class GenerateTest(unittest.TestCase):
    def test_generates_linked_bundle_and_asset_association(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            descriptor = MODULE.generate(
                ROOT / "model.json",
                "https://diagnostic.example",
                FINGERPRINT,
                output,
            )

            self.assertEqual(
                "https://diagnostic.example/melopresto-jammer/launch/cmajor-scale-drill",
                descriptor["links"][0]["href"],
            )
            association = json.loads(
                (output / ".well-known" / "assetlinks.json").read_text()
            )
            self.assertEqual(
                "com.melopresto.jammer",
                association[0]["target"]["package_name"],
            )
            catalog = json.loads(
                (output / "melopresto-jammer" / "catalog.json").read_text()
            )
            self.assertEqual(
                [
                    "C Major Scale Drill",
                    "Mary Had a Little Lamb",
                    "Twinkle, Twinkle, Little Star",
                ],
                [
                    publication["metadata"]["title"]["en"]
                    for publication in catalog["publications"]
                ],
            )
            for publication in catalog["publications"]:
                identifier = publication["metadata"]["identifier"]
                slug = identifier.rsplit("/", 1)[1]
                self_link = next(
                    link
                    for link in publication["links"]
                    if "self" in link["rel"]
                )
                self.assertEqual(
                    f"lessons/{slug}/publication.json",
                    self_link["href"],
                )
                self.assertEqual(
                    "application/webpub+json",
                    self_link["type"],
                )
                launch = output / "melopresto-jammer" / "launch" / slug
                wrapper = (
                    output
                    / "melopresto-jammer"
                    / "lessons"
                    / slug
                    / "publication.json"
                )
                cover = wrapper.with_name("cover.png")
                self.assertTrue(launch.is_file())
                self.assertTrue(wrapper.is_file())
                self.assertTrue(cover.is_file())
                self.assertIn(
                    b"Title\x00" +
                    publication["metadata"]["title"]["en"].encode("utf-8"),
                    cover.read_bytes(),
                )
                wrapper_value = json.loads(wrapper.read_text())
                self.assertEqual(
                    "publication.json",
                    next(
                        link
                        for link in wrapper_value["links"]
                        if "self" in link["rel"]
                    )["href"],
                )
                self.assertEqual(
                    f"../../launch/{slug}",
                    next(
                        link
                        for link in wrapper_value["links"]
                        if (
                            "http://opds-spec.org/acquisition/open-access"
                            in link["rel"]
                        )
                    )["href"],
                )
                native_resource = next(
                    resource
                    for resource in wrapper_value["resources"]
                    if resource["type"] ==
                    "application/vnd.jims.jimsong+json"
                )
                self.assertTrue(native_resource["href"].endswith(".melosong"))
                lesson_bytes = wrapper.with_name(
                    native_resource["href"]
                ).read_bytes()
                self.assertEqual(
                    "sha256-" + base64.b64encode(
                        hashlib.sha256(lesson_bytes).digest()
                    ).decode("ascii"),
                    native_resource["integrity"],
                )

    def test_wraps_the_exact_real_lesson_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            MODULE.generate(
                ROOT / "model.json",
                "https://diagnostic.example",
                FINGERPRINT,
                output,
            )
            source_root = (
                ROOT / json.loads((ROOT / "model.json").read_text())[
                    "lesson_source_root"
                ]
            ).resolve()
            generated = {
                path.name: path.read_bytes()
                for path in output.glob(
                    "melopresto-jammer/lessons/*/*.melosong"
                )
            }
            source = {
                path.name: path.read_bytes()
                for path in source_root.glob("*.melosong")
            }
            self.assertEqual(3, len(source))
            self.assertEqual(source, generated)

    def test_serves_new_song_filename_with_established_transport_type(self):
        handler = SERVER.RespectHandler.__new__(SERVER.RespectHandler)
        self.assertEqual(
            "application/vnd.jims.jimsong+json",
            handler.guess_type("/melopresto-jammer/lessons/drill/cmajor.melosong"),
        )

    def test_rejects_non_https_origin(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(ValueError):
                MODULE.generate(
                    ROOT / "model.json",
                    "http://diagnostic.example",
                    FINGERPRINT,
                    Path(directory),
                )


if __name__ == "__main__":
    unittest.main()
