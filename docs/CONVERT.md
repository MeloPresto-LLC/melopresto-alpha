# Convert a score to MeloPresto

Run these commands from the Alpha source root. Use Python 3.13 and a Rust toolchain that can build the locked workspace.

```sh
python3.13 -m venv .venv
. .venv/bin/activate
python -m pip install -r tools/musicxml_to_melo/requirements.txt
cargo build --manifest-path Libraries/melo/Cargo.toml --locked --release -p melo-api --example chord_name
mkdir -p out
python -m tools.musicxml_to_melo.cli stock tools/tests/fixtures/stock_musicxml_c_major.musicxml --output out/demo.melo.musicxml --analysis out/demo.analysis.json
```

This first-party example contains a short C-major exercise. The enriched output is Melo-MusicXML version 5. The analysis sidecar is a local working file and can contain names and paths from your machine. Inspect it before sharing. For more material, substitute a score you have permission to use; the converter does not check publication rights.

- [Melo-MusicXML](../notation/musicxml/README.md) documents the schema and ordinary MusicXML fallback.
- [Melo-MEI](../notation/mei/README.md) documents the direct MEI conversion and validators.
- [Melo-SmuFL](../notation/smufl/README.md) documents the proposed glyphs and implementation.
- For corpus adapters, run `python -m tools.tims_to_melo --help` and the selected subcommand's `--help`. Input corpora and analyses must be supplied separately. The toolchain does not convey a license to any corpus.
