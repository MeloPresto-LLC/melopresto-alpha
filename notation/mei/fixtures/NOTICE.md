# Fixture provenance and notices

## OpenScore Lieder (CC0-1.0)

The five `openscore-lieder-*` fixture packages and converted works draw on [OpenScore Lieder](https://musescore.com/openscore-lieder-corpus), [release v3.0.0](https://github.com/OpenScore/Lieder/tree/v3.0.0), commit `f44e962a1ff85ddcc2f6f42bed3b0c529555ee15`. The source scores and bundled automatic RomanText harmonic analyses are [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/). The MusicXML score and the corresponding MeloPresto MusicXML fixtures are conversions of those scores, marked CC0-1.0. Each package includes the verbatim corpus analysis; the MeloPresto analysis and conversion records describe the processing. These fixtures demonstrate interoperable music and analysis data, not expert validation of the automatically chosen harmonies. The `score.musicxml` files retain source score material outside the MEI comparison, such as page layout, expressive markings and source credits.

| Fixture | Song | MuseScore source Git object | Bundled analysis Git object |
| --- | --- | --- | --- |
| `openscore-lieder-lc6019054` | [An Laura](https://musescore.com/openscore-lieder-corpus/scores/6019054) | `42dc3e9865a6b84be50c80e7dcb785c0b451a0f4` | `b920efdcca31b2bf9a939bf27fb5d4002a3c84cf` |
| `openscore-lieder-lc6019300` | [Der Brautschmuck](https://musescore.com/openscore-lieder-corpus/scores/6019300) | `2b534653b561b9325935df8181ce14b128268260` | `1355bca8d5b1b2e5823e8ffb24c4c60b3c3b1610` |
| `openscore-lieder-lc6045936` | [Brautlied](https://musescore.com/openscore-lieder-corpus/scores/6045936) | `4c2afea9bab7e7ce991ce9ddaea4bb2ebaf54be6` | `5a463b599872884a1d8283c9f23f9505a4699a96` |
| `openscore-lieder-lc6050301` | [Der Erlkönig](https://musescore.com/openscore-lieder-corpus/scores/6050301) | `78e7478837a40ab85cceb0487d8cef8831c8aecb` | `ca0b2cd996087c3d5f6e4167faddb7ea8872f0b9` |
| `openscore-lieder-lc6053984` | [An eine Blume](https://musescore.com/openscore-lieder-corpus/scores/6053984) | `cf0563f431fbc9d11c46160f8e949c3a3769e99a` | `9072a2cd9bb59342e5c03f62ff15e097adc10ed1` |

## Local test material

- `melo-synthetic-001.*` — authored in this repository; structural placeholders only, no external material.
- `melo-synthetic-003.*` — authored in this repository by `tools/author_synthetic_fixtures.py` from the same structural placeholders as 001, with a Tone Diamond point stated in every staff configuration; no external material.
- `negative/*.mei` — machine-generated single-defect mutations of the synthetic fixture (`tools/gen_negative_fixtures.py`); each must fail validation.
- `voice-and-piano.*` and `generated-chord-evidence.*` are local regression fixtures.
