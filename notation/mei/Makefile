# mei-melo — MeloPresto MEI customization, validators, and direct reference path.
# Stable commands (the plan's contract); internal tools may change.
#
# Requires: python3 with lxml and saxonche (the MeloPresto venv), and xmllint.
PYTHON ?= python3
REVIEW_ROOT ?= .
CORPUS_MANIFEST ?= PRODUCTION_100_RESULTS.json

.PHONY: schemas test parity-fixtures parity-corpus

# Generate the MeloPresto MEI customization's derived validation artifacts from
# their sources: the combined RelaxNG driver (official mei-CMN + MeloPresto
# extension grammar), the official MEI Schematron layer extracted from
# mei-CMN.rng, and both transpiled Schematron stylesheets.
schemas:
	$(PYTHON) tools/gen_schema.py
	$(PYTHON) tools/transpile.py customization/melo-mei.sch --transpile-xsl tools/transpile.xsl > schema/melo-mei.sch.xsl
	$(PYTHON) tools/transpile.py schema/mei-official.sch --transpile-xsl tools/transpile.xsl > schema/mei-official.sch.xsl
	@echo "schemas generated (gen_schema.py + schxslt2 transpile)"

# Validate the customization, controlled vocabulary, positive fixtures, and
# negative fixtures; check the closed field inventory when the corpus and
# register are reachable.
test: schemas
	$(PYTHON) tools/test_chord_evidence.py
	$(PYTHON) tools/test_reference_v5.py
	$(PYTHON) tools/test_rhythm_transport.py
	$(PYTHON) tools/test_review_values.py
	xmllint --noout customization/melo-taxonomy.xml customization/melo-mei.odd customization/melo-mei.sch
	$(PYTHON) tools/parity.py --fixtures
	$(PYTHON) tools/gen_negative_fixtures.py
	$(PYTHON) tools/field_inventory.py --check --corpus 'fixtures/works/**/*.musicxml' --register 'fixtures/works/*.review-slice.json'

# Direct semantic parity over the adversarial fixtures.
parity-fixtures: schemas
	$(PYTHON) tools/parity.py --fixtures

# Direct semantic parity over the fixed 100 works. Until the conversion
# plan's release manifest lands, the default CORPUS_MANIFEST above is
# PROVISIONAL and results are labelled provisional.
parity-corpus: schemas
	$(PYTHON) tools/parity.py --corpus "$(CORPUS_MANIFEST)" --review-root "$(REVIEW_ROOT)" --provisional
