#!/bin/bash
# MeloPresto extension test harness — case-driven companion to test.sh.
#
# Usage:  ./melo-test.sh --case <id>     run one named contract case
#         ./melo-test.sh --all           run every case
#         ./melo-test.sh --list          list case ids
#
# Run from tests/. Requires xmllint, jq, and saxonche (schematron.py /
# transform.py), the same dependency set CI installs. Case ids are bound by
# the contract table in Plans/Add_JiMS_to_MusicXML.md.

set -u
RED='\033[0;31m'; GREEN='\033[0;32m'; NC='\033[0m'
PASS=0; FAIL=0; FAILED=()

# The pristine upstream schema predates every MeloPresto edit on this branch.
PRISTINE_COMMIT=c760f3e6b3cd2c5e8ac3c8b7713dfa01730b2436
# The V2 extension (urn:jims:musicxml:2) as merged: the V3 -> V2 test-only
# projection must validate under it unchanged (owner decision 2a).
V2_COMMIT=ee010533643d205d6a0d7f63f4b5a12a5818e916
# The last V3 revision before the V4 chord-name carrier.
V3_COMMIT=a1007cc63aac90acc9379cba5a0968cb01578457

xsd_ok()  { XML_CATALOG_FILES=../schema/catalog.xml xmllint --schema ../schema/musicxml.xsd "$1" --noout >/dev/null 2>&1; }
sch_ok()  { ./schematron.py validations/melo.xsl "$1" >/dev/null 2>&1; }

expect() { # expect <ok-exit?> <label> <command...>
  local want=$1; shift; local label=$1; shift
  "$@" >/dev/null 2>&1; local got=$?
  if { [ "$want" = pass ] && [ $got -eq 0 ]; } || { [ "$want" = fail ] && [ $got -ne 0 ]; }; then
    return 0
  fi
  echo "  $label: expected $want, exit=$got"
  return 1
}

# Invalid fixtures must fail FOR THE INTENDED RULE, not from malformed XML.
wellformed() { xmllint --noout "$1" 2>/dev/null; }

# The V2-V4 extension fixtures. The V5 fixtures (reference-v5, enrichment-v5,
# tone-diamond-v5) and the chord-evidence and concert-C fixtures share the melo-
# prefix but are checked by their own cases and carry no DOCTYPE or handoff entry.
extension_fixtures() {
  local f
  for f in files/melo-*.musicxml; do
    case "$f" in *-v5*|*chord-evidence*|*concert-c-deferred*) ;; *) echo "$f";; esac
  done
}

case_jammer_sound_catalog() {
  XML_CATALOG_FILES=../schema/catalog.xml xmllint --schema ../schema/sounds.xsd ../schema/sounds.xml --noout || return 1
  [ "$(xmllint --xpath 'count(//sound[@id="keyboard.jammer"])' ../schema/sounds.xml)" = "1" ] || { echo "  jammer instrument is missing or duplicated"; return 1; }
  [ "$(xmllint --xpath 'count(//sound[@id="keyboard.kuna"])' ../schema/sounds.xml)" = "0" ] || { echo "  retired instrument name remains current"; return 1; }
}

case_ngen_boundaries() {
  wellformed files/melo-ngen-boundary-high-invalid.musicxml || return 1
  wellformed files/melo-ngen-boundary-low-invalid.musicxml || return 1
  local out
  out=$(XML_CATALOG_FILES=../schema/catalog.xml xmllint --schema ../schema/musicxml.xsd files/melo-ngen-boundary-high-invalid.musicxml --noout 2>&1) && { echo "  n-gen=18 validated but must fail"; return 1; }
  echo "$out" | grep -q "n-gen" || { echo "  failure does not name n-gen"; return 1; }
  out=$(XML_CATALOG_FILES=../schema/catalog.xml xmllint --schema ../schema/musicxml.xsd files/melo-ngen-boundary-low-invalid.musicxml --noout 2>&1) && { echo "  n-gen=-18 validated but must fail"; return 1; }
  echo "$out" | grep -q "n-gen" || { echo "  failure does not name n-gen"; return 1; }
}

case_namespace_valid() {
  local f
  for f in $(extension_fixtures); do
    case "$f" in *invalid*|*foreign-namespace*) continue;; esac
    expect pass "xsd $f" xsd_ok "$f" || return 1
  done
}

case_namespace_invalid() {
  wellformed files/melo-namespace-invalid.musicxml || return 1
  expect fail "unknown melo element" xsd_ok files/melo-namespace-invalid.musicxml
}

case_chord_name_v4() {
  local valid=files/melo-chord-name-v4.musicxml
  local invalid=files/melo-chord-name-tilde-invalid.musicxml
  wellformed "$valid" || return 1
  wellformed "$invalid" || return 1
  expect pass "canonical MeloPresto chord name" xsd_ok "$valid" || return 1
  expect fail "superseded tilde marker" xsd_ok "$invalid" || return 1
  [ "$(xmllint --xpath 'string(//*[local-name()="chord-name"])' "$valid")" = "!So7/3" ] || { echo "  canonical chord name changed"; return 1; }
  expect pass "exceptional interval bass" xsd_ok files/melo-chord-bass-exception.musicxml || return 1
  expect fail "note syllable as bass" xsd_ok files/melo-chord-bass-syllable-invalid.musicxml || return 1
  local t0; t0=$(mktemp -d)
  local label
  for label in P1 m2 M7 A4 d8 AA1 AA7 dd2 dd8; do
    sed "s|Ti:m3³/Le|Do5/$label|" files/melo-chord-bass-syllable-invalid.musicxml > "$t0/bass.musicxml"
    expect pass "simple interval bass /$label" xsd_ok "$t0/bass.musicxml" || { rm -rf "$t0"; return 1; }
  done
  for label in P8 M9 AA8 dd9 dd1 AAA4 Le Fi 8 0; do
    sed "s|Ti:m3³/Le|Do5/$label|" files/melo-chord-bass-syllable-invalid.musicxml > "$t0/bass.musicxml"
    expect fail "bass /$label is not a simple interval or a degree 1 to 7" xsd_ok "$t0/bass.musicxml" || { rm -rf "$t0"; return 1; }
  done
  rm -rf "$t0"
  local bad
  for bad in files/melo-chord-bass-*-invalid.musicxml; do
    wellformed "$bad" || return 1
    expect fail "invalid bass degree $bad" xsd_ok "$bad" || return 1
  done
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  fallback_out "$valid" "$t/one.musicxml" || { echo "  chord-name fallback failed"; return 1; }
  [ "$(xmllint --xpath 'string(//direction/direction-type/words)' "$t/one.musicxml")" = "!So7/3" ] || { echo "  fallback did not preserve the visible name"; return 1; }
  [ "$(xmllint --xpath 'count(//direction/direction-type/words)' "$t/one.musicxml")" = "1" ] || { echo "  hidden chord name became visible in fallback"; return 1; }
  [ "$(xmllint --xpath 'string(//direction/direction-type/words/@default-x)' "$t/one.musicxml")" = "12" ] || { echo "  fallback lost chord-name positioning"; return 1; }
  [ "$(xmllint --xpath 'string(//direction/direction-type/words/@font-style)' "$t/one.musicxml")" = "italic" ] || { echo "  fallback lost chord-name font style"; return 1; }
  [ "$(xmllint --xpath 'string(//direction/direction-type/words/@color)' "$t/one.musicxml")" = "#112233" ] || { echo "  fallback lost chord-name colour"; return 1; }
  [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:melopresto:musicxml:4'])" "$t/one.musicxml")" = "0" ] || { echo "  MeloPresto chord carrier survived fallback"; return 1; }
  fallback_out "$t/one.musicxml" "$t/two.musicxml" || return 1
  cmp -s "$t/one.musicxml" "$t/two.musicxml" || { echo "  chord-name fallback is not idempotent"; return 1; }
}

case_collision_note_identity() {
  expect pass xsd xsd_ok files/melo-collision-720.musicxml || return 1
  expect pass sch sch_ok files/melo-collision-720.musicxml || return 1
  local n
  n=$(xmllint --xpath 'count(//*[local-name()="pitch" and namespace-uri()="urn:melopresto:musicxml:4"])' files/melo-collision-720.musicxml)
  [ "$n" = "2" ] || { echo "  expected 2 distinct MeloPresto identities, got $n"; return 1; }
}

case_earlier_namespace_unknown() {
  # Pre-alpha rule (owner decision 2026-11-19): the project's earlier namespace
  # urn:jims:musicxml:4 is not read. A document written in it is treated exactly as a
  # document in any unknown namespace: the schema refuses its elements, the projection
  # keeps them as foreign content and records no MeloPresto projection, and the
  # semantics reader finds no MeloPresto notes in it.
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  sed -e 's#urn:melopresto:musicxml:4#urn:jims:musicxml:4#' -e 's#xmlns:melo=#xmlns:jims=#' \
      -e 's#<melo:#<jims:#g' -e 's#</melo:#</jims:#g' files/melo-multi-staff.musicxml > "$t/earlier.musicxml"
  wellformed "$t/earlier.musicxml" || { echo "  derived document is not well-formed"; return 1; }
  local n; n=$(xmllint --xpath "count(//*[namespace-uri()='urn:jims:musicxml:4'])" "$t/earlier.musicxml")
  [ "$n" -gt 0 ] && [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:melopresto:musicxml:4'])" "$t/earlier.musicxml")" = "0" ] || { echo "  derived document does not use only the earlier namespace"; return 1; }
  expect pass "current spelling" xsd_ok files/melo-multi-staff.musicxml || return 1
  expect fail "earlier namespace against the current schema" xsd_ok "$t/earlier.musicxml" || return 1
  ./transform.py ../schema/melo-to-standard.xsl "$t/earlier.musicxml" > "$t/out.musicxml" 2>/dev/null || { echo "  projection failed"; return 1; }
  [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:jims:musicxml:4'])" "$t/out.musicxml")" = "$n" ] || { echo "  projection did not keep the earlier-namespace elements as foreign content"; return 1; }
  grep -q "melo-lossy-projection" "$t/out.musicxml" && { echo "  projection treated the earlier namespace as MeloPresto content"; return 1; }
  ./melo_semantics.py vectors/musicxml_conformance_v1.json "$t/earlier.musicxml" >/dev/null 2>&1 && { echo "  semantics reader read the earlier namespace"; return 1; }
  return 0
}

case_multi_staff_state() {
  expect pass xsd xsd_ok files/melo-multi-staff.musicxml || return 1
  expect pass sch sch_ok files/melo-multi-staff.musicxml || return 1
  expect fail "mismatched staff target" sch_ok files/melo-staff-target-mismatch-invalid.musicxml
}

case_tonic_ambit_v2() {
  # V2 (owner ruling 2026-08-14): tonic-ambit is first-class in the
  # staff-state; evidence vectors declare it explicitly and it must
  # validate, round-trip semantically, and strip cleanly in fallback.
  expect pass xsd xsd_ok files/melo-mid-score-state-change.musicxml || return 1
  local t; t=$(mktemp -d)
  ./transform.py ../schema/melo-to-standard.xsl files/melo-mid-score-state-change.musicxml > "$t/out.musicxml" 2>/dev/null || { echo "  fallback transform failed"; return 1; }
  [ "$(xmllint --xpath "count(//*[local-name()='tonic-ambit'])" "$t/out.musicxml")" = "0" ] || { echo "  tonic-ambit survived fallback"; return 1; }
}

case_tonic_ambit_invalid() {
  # The token is a closed enum: anything else is a validity error.
  local t; t=$(mktemp -d)
  sed 's/tonic-bounded/tonic-diagonal/' files/melo-mid-score-state-change.musicxml > "$t/bad.musicxml"
  expect fail xsd xsd_ok "$t/bad.musicxml"
}

case_mode_change_v2() {
  # M2 mode-change convention: a second staff-state at a measure
  # boundary changing only mode-rotation, per-span tonic ambits
  # explicit, everything else preserved through the fallback transform.
  expect pass xsd xsd_ok files/melo-mode-change-v2.musicxml || return 1
  expect pass sch sch_ok files/melo-mode-change-v2.musicxml || return 1
  local rotations
  rotations=$(xmllint --xpath "//*[local-name()='mode-rotation']/text()" files/melo-mode-change-v2.musicxml | tr -d '\n')
  [ "$rotations" = "05" ] || { echo "  expected mode rotations 0 then 5, got $rotations"; return 1; }
  local t; t=$(mktemp -d)
  ./transform.py ../schema/melo-to-standard.xsl files/melo-mode-change-v2.musicxml > "$t/out.musicxml" 2>/dev/null || { echo "  fallback transform failed"; return 1; }
  [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:melopresto:musicxml:4'])" "$t/out.musicxml")" = "0" ] || { echo "  MeloPresto elements survived"; return 1; }
  xmllint --schema XMLSchema.xsd ../schema/musicxml.xsd --noout >/dev/null 2>&1 || true
}

case_mid_score_state_change() {
  expect pass xsd xsd_ok files/melo-mid-score-state-change.musicxml || return 1
  expect pass sch sch_ok files/melo-mid-score-state-change.musicxml
}

case_mid_bar_state_change() {
  local f=files/melo-mid-bar-state-change.musicxml
  expect pass xsd xsd_ok "$f" || return 1
  expect pass sch sch_ok "$f" || return 1
  ./melo_semantics.py vectors/musicxml_conformance_v1.json "$f" || return 1
  [ "$(xmllint --xpath 'count(//measure/note[2]/following-sibling::attributes[*[local-name()="staff-state"]][following-sibling::note])' "$f" 2>/dev/null)" = "1" ]
}

case_absolute_reference() {
  local f
  for f in files/melo-reference-none.musicxml files/melo-reference-pitch.musicxml \
           files/melo-reference-pitch-class.musicxml files/melo-reference-hertz.musicxml; do
    expect pass "xsd $f" xsd_ok "$f" || return 1
    expect pass "sch $f" sch_ok "$f" || return 1
  done
  wellformed files/melo-reference-conflict-invalid.musicxml || return 1
  expect fail "two-form reference" xsd_ok files/melo-reference-conflict-invalid.musicxml
}

case_trajectory_linear() {
  expect pass xsd xsd_ok files/melo-trajectory-linear.musicxml || return 1
  expect pass sch sch_ok files/melo-trajectory-linear.musicxml
}
case_trajectory_cubic() {
  expect pass xsd xsd_ok files/melo-trajectory-cubic.musicxml || return 1
  expect pass sch sch_ok files/melo-trajectory-cubic.musicxml
}
case_trajectory_invalid() {
  wellformed files/melo-trajectory-discontinuous-invalid.musicxml || return 1
  expect pass "discontinuous is xsd-clean" xsd_ok files/melo-trajectory-discontinuous-invalid.musicxml || return 1
  expect fail "discontinuity rejected by schematron" sch_ok files/melo-trajectory-discontinuous-invalid.musicxml
}
case_trajectory_invalid_duration() {
  wellformed files/melo-trajectory-invalid-duration.musicxml || return 1
  expect fail "zero duration" xsd_ok files/melo-trajectory-invalid-duration.musicxml
}
case_trajectory_invalid_controls() {
  wellformed files/melo-trajectory-invalid-controls.musicxml || return 1
  expect fail "control time 1.5" xsd_ok files/melo-trajectory-invalid-controls.musicxml
}

case_provenance_embedded() {
  expect pass xsd xsd_ok files/melo-provenance.musicxml || return 1
  expect pass sch sch_ok files/melo-provenance.musicxml || return 1
  xmllint --xpath '//*[local-name()="resource"][@role="source"][@sha-256]' files/melo-provenance.musicxml >/dev/null 2>&1 || { echo "  embedded digest resource missing"; return 1; }
}
case_provenance_external() {
  xmllint --xpath '//*[local-name()="resource"][@role="master"]' files/melo-provenance.musicxml >/dev/null 2>&1 || { echo "  external master resource missing"; return 1; }
  xmllint --xpath '//*[local-name()="resource"][@role="arrangement"]' files/melo-provenance.musicxml >/dev/null 2>&1 || { echo "  arrangement resource missing"; return 1; }
}
case_provenance_invalid_role() {
  wellformed files/melo-provenance-invalid-role.musicxml || return 1
  expect fail "role=remix" xsd_ok files/melo-provenance-invalid-role.musicxml
}
case_provenance_invalid_digest() {
  wellformed files/melo-provenance-invalid-digest.musicxml || return 1
  expect fail "malformed sha-256" xsd_ok files/melo-provenance-invalid-digest.musicxml
}

fallback_out() { # fallback_out <in> <out>
  ./transform.py ../schema/melo-to-standard.xsl "$1" > "$2" 2>/dev/null
}

case_fallback_projection() {
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  fallback_out files/melo-12tet-diatonic.musicxml "$t/out.musicxml" || { echo "  transform failed"; return 1; }
  xmllint --noout "$t/out.musicxml" || return 1
  [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:melopresto:musicxml:4'])" "$t/out.musicxml")" = "0" ] || { echo "  MeloPresto elements survived projection"; return 1; }
  grep -q "melo-lossy-projection" "$t/out.musicxml" || { echo "  lossy-projection metadata missing"; return 1; }
}

case_fallback_upstream_validation() {
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  cp -R baselines/upstream/schema "$t/" || { echo "  cannot extract pristine schema"; return 1; }
  local f
  for f in files/melo-*.musicxml; do
    case "$f" in *invalid*|*foreign-namespace*) continue;; esac
    fallback_out "$f" "$t/o.musicxml" || { echo "  transform failed: $f"; return 1; }
    XML_CATALOG_FILES="$t/schema/catalog.xml" xmllint --schema "$t/schema/musicxml.xsd" "$t/o.musicxml" --noout >/dev/null 2>&1 || { echo "  pristine validation failed: $f"; return 1; }
  done
}

case_fallback_semantics() {
  ./melo_semantics.py vectors/musicxml_conformance_v1.json \
    files/melo-12tet-diatonic.musicxml \
    files/melo-12tet-chromatic.musicxml \
    files/melo-v3-m5-key-up.musicxml \
    files/melo-v3-m5-key-down.musicxml \
    files/melo-v3-m5-key-mode.musicxml
}

case_fallback_foreign_namespace() {
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  fallback_out files/melo-foreign-namespace.musicxml "$t/out.musicxml" || return 1
  grep -q "urn:example:annotations" "$t/out.musicxml" || { echo "  foreign namespace lost"; return 1; }
  [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:melopresto:musicxml:4'])" "$t/out.musicxml")" = "0" ] || { echo "  MeloPresto elements survived"; return 1; }
  return 0
}

case_fallback_idempotence() {
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  fallback_out files/melo-12tet-diatonic.musicxml "$t/one.musicxml" || return 1
  fallback_out "$t/one.musicxml" "$t/two.musicxml" || return 1
  cmp -s "$t/one.musicxml" "$t/two.musicxml" || { echo "  projection is not idempotent"; return 1; }
}

case_fallback_no_nonrust_pitch_arithmetic() {
  # The stylesheet transports Kernel-produced values; it must not compute
  # pitch. Mechanical negative check for arithmetic on MeloPresto coordinates.
  [ -f ../schema/melo-to-standard.xsl ] || { echo "  stylesheet missing"; return 1; }
  grep -nE '@n-gen[^"]*(\*|div |mod |\+|floor|round)' ../schema/melo-to-standard.xsl && { echo "  arithmetic on n-gen found"; return 1; }
  grep -nE '(700|1200)[^0-9]*(\*|div )' ../schema/melo-to-standard.xsl && { echo "  tuning arithmetic found"; return 1; }
  return 0
}

case_musescore_handoff() {
  local doc=../docs/melopresto-score-handoff.md
  [ -f "$doc" ] || { echo "  handoff document missing"; return 1; }
  local f missing=0
  for f in $(extension_fixtures); do
    grep -q "$(basename "$f")" "$doc" || { echo "  handoff does not map $(basename "$f")"; missing=1; }
  done
  grep -q "12-edo" "$doc" && grep -qi "non-12-edo" "$doc" && grep -qi "continuous-tuning" "$doc" || { echo "  three visual milestones not all named"; missing=1; }
  return $missing
}

# ---------------------------------------------------------------------------
# Multi-part documents (owner rule 2026-08-19): several MeloPresto parts allowed,
# mixed MeloPresto + stock parts allowed, every MeloPresto part shares one state timeline.
# Every fixture now carries its DOCTYPE, so these cases also prove the
# harness resolves the MusicXML DTD offline through schema/catalog.xml
# (Saxon and xmllint alike) — the shape of real-world exports.
# ---------------------------------------------------------------------------

case_multi_part_shared() {
  grep -q '<!DOCTYPE score-partwise' files/melo-multi-part-shared.musicxml || { echo "  fixture lacks its DOCTYPE"; return 1; }
  expect pass xsd xsd_ok files/melo-multi-part-shared.musicxml || return 1
  expect pass sch sch_ok files/melo-multi-part-shared.musicxml || return 1
  ./melo_shared_timeline.py files/melo-multi-part-shared.musicxml || return 1
  [ "$(grep -c '<melo:staff-state>' files/melo-multi-part-shared.musicxml)" = 4 ] || { echo "  expected two parts x two states"; return 1; }
}
case_mid_bar_shared_timeline() {
  local source=files/melo-multi-part-shared.musicxml
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  python3 - "$source" "$t/misaligned.musicxml" <<'PY'
import sys
import xml.etree.ElementTree as ET
tree = ET.parse(sys.argv[1])
root = tree.getroot()
measure = root.findall("part")[1].findall("measure")[1]
forward = ET.Element("forward")
ET.SubElement(forward, "duration").text = "4"
measure.insert(0, forward)
tree.write(sys.argv[2], encoding="unicode", xml_declaration=True)
PY
  expect pass "misaligned exact timeline is xsd-clean" xsd_ok "$t/misaligned.musicxml" || return 1
  if ./melo_shared_timeline.py "$t/misaligned.musicxml" >/dev/null 2>&1; then
    echo "  exact-time validator accepted different mid-bar state positions"; return 1
  fi
  return 0
}
case_multi_part_mixed() {
  expect pass xsd xsd_ok files/melo-multi-part-mixed.musicxml || return 1
  expect pass sch sch_ok files/melo-multi-part-mixed.musicxml || return 1
  # the stock part carries no MeloPresto content at all
  awk '/<part id="P2">/,/<\/part>/' files/melo-multi-part-mixed.musicxml | grep -q 'melo:' && { echo "  stock part carries MeloPresto content"; return 1; }
  return 0
}
case_multi_part_divergent() {
  wellformed files/melo-multi-part-divergent-invalid.musicxml || return 1
  expect pass "divergent is xsd-clean" xsd_ok files/melo-multi-part-divergent-invalid.musicxml || return 1
  local out
  out=$(./schematron.py validations/melo.xsl files/melo-multi-part-divergent-invalid.musicxml 2>&1) && { echo "  divergent timelines validated but must fail"; return 1; }
  echo "$out" | grep -q "shares one melo:staff-state timeline" || { echo "  failure does not name the shared-timeline rule"; return 1; }
}
case_multi_part_perstaff_differs() {
  # Milestone 10: parts are compared on the Kernel's shared projection, which
  # omits only per-staff extent. Four SATB voices may carry distinct bounds but
  # must carry one shared tonic ambit.
  local f=files/melo-multi-part-perstaff-differs.musicxml
  grep -q '<!DOCTYPE score-partwise' "$f" || { echo "  fixture lacks its DOCTYPE"; return 1; }
  expect pass xsd xsd_ok "$f" || return 1
  expect pass sch sch_ok "$f" || return 1
  # It really does differ in extent, or it proves nothing.
  [ "$(grep -c 'lower-n-per="1"' "$f")" = 4 ] || { echo "  expected four states at upper vocal bounds"; return 1; }
  [ "$(grep -c 'lower-n-per="0"' "$f")" = 4 ] || { echo "  expected four states at lower vocal bounds"; return 1; }
  grep -q '<melo:tonic-ambit>tonic-bounded</melo:tonic-ambit>' "$f" || { echo "  no tonic-bounded staff"; return 1; }
  # ...and every shared musical field is identical across the four parts.
  [ "$(grep -c '<melo:generator-cents>700.0</melo:generator-cents>' "$f")" = 8 ] || { echo "  generator cents are not shared"; return 1; }
  return 0
}
case_satb_frere_jacques() {
  local f=files/melo-satb-frere-jacques.musicxml
  # The original score is preserved evidence, including its exact title.
  grep -q '<work-title>Frère Jacques — SATB round (MeloStaff)</work-title>' "$f" || { echo "  fixture does not use the proper title Frère Jacques"; return 1; }
  expect pass xsd xsd_ok "$f" || return 1
  expect pass sch sch_ok "$f" || return 1
  [ "$(xmllint --xpath 'count(/score-partwise/part)' "$f")" = "4" ] || { echo "  expected four SATB parts"; return 1; }
  [ "$(xmllint --xpath 'count(/score-partwise/part/measure)' "$f")" = "56" ] || { echo "  expected fourteen measures in each part"; return 1; }
  [ "$(xmllint --xpath 'count(//note[pitch])' "$f")" = "128" ] || { echo "  expected the 32-note melody in every part"; return 1; }
  [ "$(xmllint --xpath "count(//*[local-name()='note'][*[local-name()='pitch']][*[local-name()='pitch' and namespace-uri()='urn:melopresto:musicxml:4']])" "$f")" = "128" ] || { echo "  a sounding note lacks its MeloPresto pitch identity"; return 1; }
  [ "$(xmllint --xpath "string(//*[local-name()='melody-part'])" "$f")" = "soprano" ] || { echo "  Soprano is not the declared melody part"; return 1; }
  [ "$(xmllint --xpath "count(//*[local-name()='staff-state'])" "$f")" = "4" ] || { echo "  expected one MeloPresto state per part"; return 1; }
  [ "$(xmllint --xpath "count(//*[local-name()='tonic-ambit'][text()='tonic-centered'])" "$f")" = "4" ] || { echo "  the shared tonic-centered ambit is incomplete"; return 1; }
  [ "$(xmllint --xpath "count(//*[local-name()='reference-pitch'][@key-number='62'])" "$f")" = "4" ] || { echo "  the shared Re0 reference is incomplete"; return 1; }
  [ "$(grep -c 'extent lower-n-per="1" lower-n-gen="-1" upper-n-per="1" upper-n-gen="1"' "$f")" = "1" ] || { echo "  Soprano So4–La5 extent is missing"; return 1; }
  [ "$(grep -c 'extent lower-n-per="0" lower-n-gen="-1" upper-n-per="0" upper-n-gen="1"' "$f")" = "2" ] || { echo "  Alto/Tenor So3–La4 extents are missing"; return 1; }
  [ "$(grep -c 'extent lower-n-per="-1" lower-n-gen="-1" upper-n-per="-1" upper-n-gen="1"' "$f")" = "1" ] || { echo "  Bass So2–La3 extent is missing"; return 1; }
  [ "$(xmllint --xpath "string(/score-partwise/part[@id='P1']/measure[note[pitch]][1]/@number)" "$f")" = "1" ] || { echo "  Soprano does not enter in measure 1"; return 1; }
  [ "$(xmllint --xpath "string(/score-partwise/part[@id='P2']/measure[note[pitch]][1]/@number)" "$f")" = "3" ] || { echo "  Alto does not enter in measure 3"; return 1; }
  [ "$(xmllint --xpath "string(/score-partwise/part[@id='P3']/measure[note[pitch]][1]/@number)" "$f")" = "5" ] || { echo "  Tenor does not enter in measure 5"; return 1; }
  [ "$(xmllint --xpath "string(/score-partwise/part[@id='P4']/measure[note[pitch]][1]/@number)" "$f")" = "7" ] || { echo "  Bass does not enter in measure 7"; return 1; }
  local soprano_ngen soprano_rhythm part
  soprano_ngen=$(xmllint --xpath "/score-partwise/part[@id='P1']/measure/note/*[local-name()='pitch' and namespace-uri()='urn:melopresto:musicxml:4']/@n-gen" "$f")
  soprano_rhythm=$(xmllint --xpath "/score-partwise/part[@id='P1']/measure/note[pitch]/duration/text()" "$f")
  for part in P2 P3 P4; do
    [ "$(xmllint --xpath "/score-partwise/part[@id='$part']/measure/note/*[local-name()='pitch' and namespace-uri()='urn:melopresto:musicxml:4']/@n-gen" "$f")" = "$soprano_ngen" ] || { echo "  $part does not carry the same MeloPresto melody"; return 1; }
    [ "$(xmllint --xpath "/score-partwise/part[@id='$part']/measure/note[pitch]/duration/text()" "$f")" = "$soprano_rhythm" ] || { echo "  $part does not carry the same rhythm"; return 1; }
  done
  [ "$(xmllint --xpath 'sum(//note/duration)' "$f")" = "896" ] || { echo "  score duration is not fourteen complete 4/4 measures per part"; return 1; }
  return 0
}
case_shared_timeline_narrowing() {
  # The narrowing must be exactly the one per-staff field: a divergence in any
  # shared musical field is still refused, and the rule still fires at all.
  local out
  out=$(./schematron.py validations/melo.xsl files/melo-multi-part-divergent-invalid.musicxml 2>&1) && {
    echo "  a musical-field divergence validated but must fail"; return 1; }
  echo "$out" | grep -q "per-staff field melo:extent" || {
    echo "  the failure message does not state the narrowed rule"; return 1; }
  # The schematron transcribes the Kernel's own exclusion list; if it ever
  # names a field the Kernel does not, this is where the drift shows.
  grep -q "MELO_STAFF_STATE_PER_STAFF_FIELDS" validations/melo.sch || {
    echo "  the rule no longer cites the Kernel constant it transcribes"; return 1; }
  # Four occurrences: text nodes and attributes, in each half of the comparison.
  local excluded
  excluded=$(grep -o "ancestor::melo:extent" validations/melo.sch | wc -l | tr -d ' ')
  [ "$excluded" = 4 ] || { echo "  expected the extent-only exclusion four times, found $excluded"; return 1; }
  # The prose authorities must state the same contract as the executable rule:
  # extent is per staff, while tonic ambit is one song-wide melody fact.
  local doc
  for doc in ../schema/melopresto-extension.md ../docs/melopresto-score-handoff.md; do
    grep -q 'per-staff field `melo:extent`' "$doc" || {
      echo "  $doc does not state the extent-only per-staff rule"; return 1; }
    grep -q 'song-wide' "$doc" || {
      echo "  $doc does not state the song-wide tonic-ambit rule"; return 1; }
    if grep -q 'per-staff fields `melo:extent` and `melo:tonic-ambit`' "$doc"; then
      echo "  $doc still misclassifies tonic ambit as per-staff"; return 1
    fi
    if grep -q 'tonic ambit is derived per staff' "$doc"; then
      echo "  $doc still says tonic ambit is derived per staff"; return 1
    fi
  done
  return 0
}

case_songwide_tonic_ambit() {
  local source=files/melo-multi-part-perstaff-differs.musicxml
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  perl -0pe 'if (++$n == 1) { s/tonic-bounded/tonic-centered/ }' "$source" > "$t/first.musicxml"
  perl -0pe 's/tonic-bounded/tonic-centered/g; s/tonic-centered/tonic-bounded/' "$source" > "$t/second.musicxml"
  expect pass "conflicting ambit is xsd-clean" xsd_ok "$t/first.musicxml" || return 1
  expect fail "first-direction conflicting ambit" sch_ok "$t/first.musicxml" || return 1
  expect pass "reverse conflicting ambit is xsd-clean" xsd_ok "$t/second.musicxml" || return 1
  expect fail "reverse-direction conflicting ambit" sch_ok "$t/second.musicxml"
}

case_extent_two_bounds() {
  local source=files/melo-12tet-diatonic.musicxml
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  expect pass "two-bound extent" xsd_ok "$source" || return 1
  perl -0pe 's/ upper-n-gen="-2"//' "$source" > "$t/missing.musicxml"
  expect fail "missing upper bound" xsd_ok "$t/missing.musicxml" || return 1
  perl -0pe 's/lower-n-gen="-2"/lower-n-gen="18"/' "$source" > "$t/out-of-range.musicxml"
  expect fail "out-of-range lower class" xsd_ok "$t/out-of-range.musicxml"
}

case_melody_part_designation() {
  local source=files/melo-provenance.musicxml
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  # Absence is valid and means Soprano to consumers.
  expect pass "absent designation" xsd_ok "$source" || return 1
  local role
  for role in soprano alto tenor bass; do
    sed "s#</melo:provenance>#</melo:provenance><melo:melody-part>$role</melo:melody-part>#" "$source" > "$t/$role.musicxml"
    expect pass "$role designation" xsd_ok "$t/$role.musicxml" || return 1
  done
  sed 's#</melo:provenance>#</melo:provenance><melo:melody-part>baritone</melo:melody-part>#' "$source" > "$t/invalid.musicxml"
  expect fail "invalid designation" xsd_ok "$t/invalid.musicxml"
}
case_doctype_resolution() {
  # Every MeloPresto fixture declares the MusicXML DTD; XSD and Schematron must both
  # resolve it locally (no network) — the export shape of MuseScore and others.
  local f n=0
  for f in $(extension_fixtures); do
    grep -q '<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML' "$f" || { echo "  $f lacks its DOCTYPE"; return 1; }
    n=$((n+1))
  done
  [ $n -gt 0 ] || return 1
  expect pass "sch on a doctype'd document" sch_ok files/melo-provenance.musicxml
}

# ---------------------------------------------------------------------------
# V3 change events (owner decisions 1a/2a/3a/4a, 2026-08-16).
# ---------------------------------------------------------------------------

V3_FIXTURES="files/melo-v3-m5-mode.musicxml files/melo-v3-m5-key-up.musicxml files/melo-v3-m5-key-down.musicxml files/melo-v3-m5-scale.musicxml files/melo-v3-m5-key-mode.musicxml files/melo-v3-m5-syshead.musicxml"

case_reference_explicit_none() {
  # V3: the Kernel serializes an explicit reference on every state; the
  # placement-only form is melo:none. Exactly one form, or the XSD choice
  # rejects the state; an explicit none is still the inferred fallback anchor.
  expect pass xsd xsd_ok files/melo-reference-none-explicit.musicxml || return 1
  expect pass sch sch_ok files/melo-reference-none-explicit.musicxml || return 1
  wellformed files/melo-reference-none-multiple-invalid.musicxml || return 1
  expect fail "none plus pitch-class" xsd_ok files/melo-reference-none-multiple-invalid.musicxml || return 1
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  fallback_out files/melo-reference-none-explicit.musicxml "$t/out.musicxml" || { echo "  fallback transform failed"; return 1; }
  grep -q "inferred-re0-d4" "$t/out.musicxml" || { echo "  explicit none must project as the inferred anchor"; return 1; }
  fallback_out files/melo-reference-pitch.musicxml "$t/ref.musicxml" || return 1
  grep -q "explicit-reference" "$t/ref.musicxml" || { echo "  bound reference must project as explicit"; return 1; }
}

case_change_events_v3() {
  # The six Milestone-5 pieces as Kernel-enriched V3: every state carries a
  # reference, every later state is followed IMMEDIATELY by its melo:change
  # in the same attributes, and each (previous state, own state, change)
  # tuple is a Kernel-pinned vector (tests/melo_change_events.py — the only
  # semantic-agreement check; it never re-derives a change).
  local f
  for f in $V3_FIXTURES; do
    expect pass "xsd $f" xsd_ok "$f" || return 1
    expect pass "sch $f" sch_ok "$f" || return 1
    [ "$(xmllint --xpath 'count(//*[local-name()="staff-state"])' "$f")" = "2" ] || { echo "  $f: expected two staff-states"; return 1; }
    [ "$(xmllint --xpath 'count(//*[local-name()="staff-state"][not(*[local-name()="reference"])])' "$f")" = "0" ] || { echo "  $f: a state lacks melo:reference"; return 1; }
    [ "$(xmllint --xpath 'count(//*[local-name()="change"])' "$f")" = "1" ] || { echo "  $f: expected one melo:change"; return 1; }
    [ "$(xmllint --xpath 'count(//*[local-name()="change"][preceding-sibling::*[1][local-name()="staff-state"]])' "$f")" = "1" ] || { echo "  $f: melo:change not immediately after its state"; return 1; }
    grep -qiE 'terrain|dot_stacks|period_offset|ordinate|trumps' "$f" && { echo "  $f: indicator terrain leaked into MusicXML"; return 1; }
  done
  ./melo_change_events.py vectors/melo_change_events_v3.json $V3_FIXTURES || { echo "  tuple oracle rejected a valid fixture"; return 1; }
  # Owner's worked example, in plain elements: key then mode, key vector -1:3 up, Do -> La.
  local f=files/melo-v3-m5-key-mode.musicxml
  [ "$(xmllint --xpath 'string(//*[local-name()="change"]/*[local-name()="kind"][1])' "$f")" = "key" ] || return 1
  [ "$(xmllint --xpath 'string(//*[local-name()="change"]/*[local-name()="kind"][2])' "$f")" = "mode" ] || return 1
  grep -q '<melo:key-change n-per="-1" n-gen="3" direction="up"/>' "$f" || { echo "  key vector/direction wrong"; return 1; }
  grep -q 'old-tonic-label="Do" new-tonic-n-gen="1" new-tonic-label="La"' "$f" || { echo "  tonic identities wrong"; return 1; }
  grep -q '<melo:key-change n-per="-1" n-gen="1" direction="down"/>' files/melo-v3-m5-key-down.musicxml || { echo "  key-down direction wrong"; return 1; }
  grep -q 'old-collection-rotation="0" new-collection-rotation="-3"' files/melo-v3-m5-scale.musicxml || { echo "  scale rotation wrong"; return 1; }
}

case_change_events_invalid() {
  # Each corruption fails FOR THE INTENDED LAYER (owner decision 1a: the
  # tuple oracle catches a flipped summary AND a state corrupted while its
  # summary is left stale; schematron catches kind order/uniqueness and
  # kind/child presence; the XSD catches placement and terrain).
  local f out
  for f in files/melo-change-*-invalid.musicxml; do wellformed "$f" || { echo "  $f malformed"; return 1; }; done
  for f in files/melo-change-stale-invalid.musicxml files/melo-change-direction-invalid.musicxml; do
    expect pass "xsd $f" xsd_ok "$f" || return 1
    expect pass "sch $f" sch_ok "$f" || return 1
    ./melo_change_events.py vectors/melo_change_events_v3.json "$f" >/dev/null 2>&1 && { echo "  $f: tuple oracle accepted a corrupted document"; return 1; }
  done
  for f in files/melo-change-kind-order-invalid.musicxml files/melo-change-kind-duplicate-invalid.musicxml files/melo-change-missing-child-invalid.musicxml; do
    expect pass "xsd $f" xsd_ok "$f" || return 1
    out=$(./schematron.py validations/melo.xsl "$f" 2>&1) && { echo "  $f validated but must fail"; return 1; }
    echo "$out" | grep -q "melo:kind\|melo:key-change" || { echo "  $f: failure does not name the kind rule"; return 1; }
  done
  expect fail "change before its state" xsd_ok files/melo-change-placement-invalid.musicxml || return 1
  expect fail "terrain in summary" xsd_ok files/melo-change-terrain-invalid.musicxml || return 1
}

case_v2_projection() {
  # Test-only V3 -> V2 projection (owner decision 2a; not a public
  # conversion contract): drop melo:change and the V3-only melo:none form,
  # rewrite the namespace, validate under the V2 schema as merged.
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  cp -R baselines/v2/schema "$t/" || { echo "  cannot extract the V2 schema"; return 1; }
  grep -q 'urn:jims:musicxml:2' "$t/schema/jims.xsd" || { echo "  extracted schema is not V2"; return 1; }
  local f
  for f in $V3_FIXTURES files/melo-reference-none-explicit.musicxml; do
    python3 - "$f" "$t/$(basename "$f")" <<'PY'
import re, sys
s = open(sys.argv[1]).read()
s = re.sub(r'\n\s*<melo:change>.*?</melo:change>', '', s, flags=re.S)
s = re.sub(r'\n\s*<melo:reference><melo:none/></melo:reference>', '', s)
s = re.sub(
    r'<melo:extent lower-n-per="(-?\d+)" lower-n-gen="-2" upper-n-per="(-?\d+)" upper-n-gen="-2"/>',
    lambda m: f'<melo:extent lower-do-register="{int(m.group(1)) + 3}" period-count="{int(m.group(2)) - int(m.group(1))}"/>',
    s,
)
s = s.replace('melo:tonic-ambit', 'melo:tonic-extent')   # V2 (frozen) spelled the element tonic-extent; renamed tonic-ambit 2026-08-19
# The frozen V2 schema predates the 2026-09-11 namespace rename: project back to its retired stem and prefix.
s = s.replace('urn:melopresto:musicxml:4', 'urn:jims:musicxml:2').replace('xmlns:melo=', 'xmlns:jims=').replace('<melo:', '<jims:').replace('</melo:', '</jims:')
open(sys.argv[2], 'w').write(s)
PY
    XML_CATALOG_FILES="$t/schema/catalog.xml" xmllint --schema "$t/schema/musicxml.xsd" "$t/$(basename "$f")" --noout >/dev/null 2>&1 || { echo "  V2 projection of $f does not validate under V2"; return 1; }
  done
}

case_v3_compatibility() {
  local t; t=$(mktemp -d); trap "rm -rf $t" RETURN
  cp -R baselines/v3/schema baselines/v3/tests "$t/" || { echo "  cannot extract V3 evidence"; return 1; }
  grep -q 'urn:jims:musicxml:3' "$t/schema/jims.xsd" || { echo "  extracted schema is not V3"; return 1; }
  XML_CATALOG_FILES="$t/schema/catalog.xml" xmllint --schema "$t/schema/musicxml.xsd" "$t/tests/files/jims-reference-none-explicit.musicxml" --noout >/dev/null 2>&1 || { echo "  frozen V3 document no longer validates under V3"; return 1; }
}

case_reference_timeline_v5() {
  local file
  for file in files/melo-reference-v5-{12,7,5}-tet.musicxml; do
    expect pass "V5 configuration XSD $file" xsd_ok "$file" || return 1
    expect pass "V5 canonical reference $file" sch_ok "$file" || return 1
  done
  for file in files/melo-reference-v5-*-invalid.musicxml; do
    wellformed "$file" || return 1
    expect fail "V5 refuses malformed authority $file" sch_ok "$file" || return 1
  done
  for file in files/melo-reference-v5-{numeric,absolute-event,zero-time}-invalid.musicxml; do
    expect fail "V5 structural refusal $file" xsd_ok "$file" || return 1
  done
  local temporary; temporary=$(mktemp -d)
  trap "rm -rf $temporary" RETURN
  for file in files/melo-enrichment-v5-{12,7,5}-tet.musicxml; do
    expect pass "V5 enriched fixture XSD $file" xsd_ok "$file" || return 1
    expect pass "V5 enriched fixture semantic rules $file" sch_ok "$file" || return 1
    ./melo_change_events.py vectors/melo_enrichment_v5.json "$file" || return 1
  done
  # Corrupt separate authorities while keeping the XML structurally valid.
  # Pure vector lookup must catch each mutation without computing pitch.
  sed 's/n-per="-1" n-gen="3"/n-per="1" n-gen="-3"/' files/melo-enrichment-v5-7-tet.musicxml > "$temporary/reversed.musicxml"
  sed 's/initial-pitch step="D"/initial-pitch step="E"/' files/melo-enrichment-v5-7-tet.musicxml > "$temporary/root.musicxml"
  sed 's/<melo:pitch n-per="1" n-gen="-2"/<melo:pitch n-per="1" n-gen="-1"/' files/melo-enrichment-v5-7-tet.musicxml > "$temporary/note.musicxml"
  for file in "$temporary/reversed.musicxml" "$temporary/root.musicxml" "$temporary/note.musicxml"; do
    expect fail "V5 pinned vector rejects changed authority $file" ./melo_change_events.py vectors/melo_enrichment_v5.json "$file" || return 1
  done
  fallback_out files/melo-reference-v5-7-tet.musicxml "$temporary/one.musicxml" || return 1
  [ "$(xmllint --xpath "count(//*[namespace-uri()='urn:melopresto:musicxml:5'])" "$temporary/one.musicxml")" = "0" ] || return 1
  [ "$(xmllint --xpath "string(//miscellaneous-field[@name='melo-fallback-anchor'])" "$temporary/one.musicxml")" = "spelled-initial-with-relative-events" ] || return 1
  expect pass "V5 fallback syntax" xsd_ok "$temporary/one.musicxml" || return 1
  fallback_out "$temporary/one.musicxml" "$temporary/two.musicxml" || return 1
  cmp -s "$temporary/one.musicxml" "$temporary/two.musicxml" || return 1
}

case_tone_diamond_v5() {
  # The optional Tone Diamond point sits directly after period-cents; the
  # Schematron diamond rule refuses a point outside the diamond.
  expect pass "Tone Diamond point XSD" xsd_ok files/melo-tone-diamond-v5.musicxml || return 1
  expect pass "Tone Diamond point semantic rules" sch_ok files/melo-tone-diamond-v5.musicxml || return 1
  wellformed files/melo-tone-diamond-v5-outside-invalid.musicxml || return 1
  expect pass "outside point is structurally valid" xsd_ok files/melo-tone-diamond-v5-outside-invalid.musicxml || return 1
  expect fail "outside point refused by the diamond rule" sch_ok files/melo-tone-diamond-v5-outside-invalid.musicxml || return 1
  local temporary; temporary=$(mktemp -d)
  trap "rm -rf $temporary" RETURN
  sed 's|<melo:period-cents>1200</melo:period-cents><melo:tone-diamond x="60" y="40"/>|<melo:tone-diamond x="60" y="40"/><melo:period-cents>1200</melo:period-cents>|' files/melo-tone-diamond-v5.musicxml > "$temporary/misplaced.musicxml"
  sed 's|<melo:tone-diamond x="60" y="40"/>|<melo:tone-diamond x="60"/>|' files/melo-tone-diamond-v5.musicxml > "$temporary/missing-y.musicxml"
  sed 's|<melo:tone-diamond x="60" y="40"/>|<melo:tone-diamond x="60" y="101"/>|' files/melo-tone-diamond-v5.musicxml > "$temporary/y-range.musicxml"
  expect fail "Tone Diamond point must follow period-cents" xsd_ok "$temporary/misplaced.musicxml" || return 1
  expect fail "Tone Diamond point needs both coordinates" xsd_ok "$temporary/missing-y.musicxml" || return 1
  expect fail "y outside its range refused" sch_ok "$temporary/y-range.musicxml" || return 1
}

case_namespace_current_audit() {
  local file
  for file in ../README.md ../schema/REFERENCE_V5.md ../schema/melopresto-extension.md ../docs/melopresto-score-handoff.md; do
    grep -q 'urn:melopresto:musicxml:5' "$file" || { echo "  current contract absent from $file"; return 1; }
  done
  for file in files/melo-reference-v5-{12,7,5}-tet.musicxml files/melo-enrichment-v5-{12,7,5}-tet.musicxml; do
    grep -q 'urn:melopresto:musicxml:5' "$file" || return 1
    if grep -Eq 'urn:jims:|urn:melopresto:musicxml:[1-4]' "$file"; then
      echo "  historical namespace in current fixture $file"; return 1
    fi
  done
}

ALL_CASES="reference-timeline-v5 tone-diamond-v5 jammer-sound-catalog chord-name-v4 ngen-boundaries namespace-valid namespace-invalid earlier-namespace-unknown collision-note-identity multi-staff-state mid-score-state-change mid-bar-state-change tonic-ambit-v2 tonic-ambit-invalid mode-change-v2 absolute-reference trajectory-linear trajectory-cubic trajectory-invalid trajectory-invalid-duration trajectory-invalid-controls provenance-embedded provenance-external provenance-invalid-role provenance-invalid-digest fallback-projection fallback-upstream-validation fallback-semantics fallback-foreign-namespace fallback-idempotence fallback-no-nonrust-pitch-arithmetic musescore-handoff reference-explicit-none change-events-v3 change-events-invalid v2-projection v3-compatibility namespace-current-audit multi-part-shared mid-bar-shared-timeline multi-part-mixed multi-part-divergent multi-part-perstaff-differs satb-frere-jacques shared-timeline-narrowing songwide-tonic-ambit extent-two-bounds melody-part-designation doctype-resolution"

run_case() {
  local id=$1
  local fn="case_${id//-/_}"
  echo -ne "Case: $id ... "
  if $fn; then echo -e "${GREEN}PASS${NC}"; ((PASS++)); else echo -e "${RED}FAIL${NC}"; ((FAIL++)); FAILED+=("$id"); fi
}

main() {
  case "${1:-}" in
    --list) for c in $ALL_CASES; do echo "$c"; done; exit 0;;
    --all) for c in $ALL_CASES; do run_case "$c"; done;;
    --case) [ -n "${2:-}" ] || { echo "usage: $0 --case <id>"; exit 2; }
            echo "$ALL_CASES" | tr ' ' '\n' | grep -qx "$2" || { echo "unknown case: $2"; exit 2; }
            run_case "$2";;
    *) echo "usage: $0 --case <id> | --all | --list"; exit 2;;
  esac
  echo "cases passed: $PASS, failed: $FAIL"
  [ $FAIL -eq 0 ] || { echo "failed: ${FAILED[*]}"; exit 1; }
}
main "$@"
