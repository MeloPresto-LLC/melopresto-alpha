# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
package melopresto.catalog

import rego.v1

# Publication policy only. Musical behavior remains in the existing Rust runtime.
violation(rule, profile, message, values) := {"rule": rule, "profile": profile, "message": message, "values": values}

violations contains violation("CAT001", p.profile_id, "catalog repeats a profile identifier", p.profile_id) if {
	some i, j
	i < j
	p := input.profiles[i].profile
	p.profile_id == input.profiles[j].profile.profile_id
}

violations contains violation("CAT002", p.profile_id, "profile identifier must match its source filename", row.path) if {
	some row in input.profiles
	p := row.profile
	not endswith(row.path, sprintf("/profiles/%s.json", [p.profile_id]))
}

violations contains violation("CAT002", p.profile_id, "published profiles must be built-in with nonblank identifiers and labels", p.display_name) if {
	some row in input.profiles
	p := row.profile
	p.profile_kind != "built_in"
}

violations contains violation("CAT002", p.profile_id, "profile identifier or label is blank", p.display_name) if {
	some row in input.profiles
	p := row.profile
	some value in [p.profile_id, p.display_name]
	trim_space(value) == ""
}

violations contains violation("CAT003", p.profile_id, "profile repeats a capability fact", [a.domain, a.key]) if {
	some row in input.profiles
	p := row.profile
	some i, j
	i < j
	a := p.facts[i]
	b := p.facts[j]
	a.domain == b.domain
	a.key == b.key
}

invalid_map(m) if m.source_range.minimum >= m.source_range.maximum
invalid_map(m) if m.target_range.minimum >= m.target_range.maximum
invalid_map(m) if m.preferred_rate > m.maximum_rate

violations contains violation("CAT004", p.profile_id, "control ranges must increase and preferred rate cannot exceed maximum", m) if {
	some row in input.profiles
	p := row.profile
	some m in object.get(p, "control_maps", [])
	invalid_map(m)
}

violations contains violation("CAT005", p.profile_id, "expression has more than one control mapping", a.source_semantic) if {
	some row in input.profiles
	p := row.profile
	maps := object.get(p, "control_maps", [])
	some i, j
	i < j
	a := maps[i]
	b := maps[j]
	a.source_semantic == b.source_semantic
}

violations contains violation("CAT006", p.profile_id, "controls in the same scope share a destination", a.destination) if {
	some row in input.profiles
	p := row.profile
	maps := object.get(p, "control_maps", [])
	some i, j
	i < j
	a := maps[i]
	b := maps[j]
	a.scope == b.scope
	a.destination == b.destination
}

capability_present(p, required) if {
	some f in p.facts
	f.domain == required.domain
	f.key == required.key
	f.value == required.expected
}

violations contains violation("CAT007", p.profile_id, "control's required capability is not confirmed by this profile", m.required_capability) if {
	some row in input.profiles
	p := row.profile
	some m in object.get(p, "control_maps", [])
	not capability_present(p, m.required_capability)
}

references(p) := source | facts if {
	source := {r | some r in p.source_evidence}
	facts := {r | some f in p.facts; some part in split(object.get(f, "evidence", ""), ";"); r := trim_space(part); r != ""}
}

resolved(ref) if {
	some e in input.evidence
	e.reference == ref
	e.exists == true
}

violations contains violation("CAT008", p.profile_id, "evidence reference is missing or its JSON fragment cannot be resolved", ref) if {
	some row in input.profiles
	p := row.profile
	some ref in references(p)
	not resolved(ref)
}

profile_evidence(e) if endswith(e.path, "-facts.json")
profile_evidence(e) if endswith(e.path, "-e2e.json")

violations contains violation("CAT009", p.profile_id, "evidence is addressed to another profile", e.reference) if {
	some row in input.profiles
	p := row.profile
	some ref in references(p)
	some e in input.evidence
	e.reference == ref
	profile_evidence(e)
	split(e.fragment, "/")[0] != p.profile_id
}

generated(p) if {
	some row in input.claims
	row.claim.profile_id == p.profile_id
}

supported(p, f) if {
	some ref in p.source_evidence
	some e in input.evidence
	e.reference == ref
	endswith(e.path, "-facts.json")
	e.exists
	some observed in e.node.facts
	observed.domain == f.domain
	observed.key == f.key
	observed.value == f.value
	object.get(f, "evidence", "") == concat("; ", [citation.reference | some citation in observed.evidence])
}

violations contains violation("CAT010", p.profile_id, "generated fact or its citations disagree with measured facts", f) if {
	some row in input.profiles
	p := row.profile
	generated(p)
	some f in p.facts
	not supported(p, f)
}

claim_endpoint(c) := {"route_prefix": object.get(c, "route", "vst3"), "stable_id_prefix": c.plugin.name, "firmware_prefix": c.plugin.version_prefix} if {
	not object.get(c.plugin, "package", false)
}

claim_endpoint(c) := {"route_prefix": c.route, "stable_id_prefix": sprintf("%s/%s", [c.plugin.package, c.plugin.plugin_id]), "firmware_prefix": sprintf("%s (%d)", [c.plugin.version_name, c.plugin.version_code])} if {
	c.plugin.package
}

violations contains violation("CAT011", p.profile_id, "profile identity/build/route differs from the measured claim", {"profile": p.endpoint_match, "claim": claim_endpoint(c)}) if {
	some row in input.profiles
	p := row.profile
	some source in input.claims
	c := source.claim
	c.profile_id == p.profile_id
	p.endpoint_match != claim_endpoint(c)
}

# AAP/check records use a Boolean pass; desktop end-to-end records use status plus checks.
passed(n) if {
	n.pass == true
	object.get(n, "status", "pass") == "pass"
	every check in object.get(n, "checks", []) { check.pass == true }
}

passed(n) if {
	not "pass" in object.keys(n)
	n.status == "pass"
	count(n.checks) > 0
	every check in n.checks { check.pass == true }
}

violations contains violation("CAT012", p.profile_id, "cited end-to-end result did not pass", e.reference) if {
	some row in input.profiles
	p := row.profile
	some ref in references(p)
	some e in input.evidence
	e.reference == ref
	endswith(e.path, "-e2e.json")
	e.exists
	not passed(e.node)
}

violations contains violation("CAT012", p.profile_id, "end-to-end build does not match the profile", e.reference) if {
	some row in input.profiles
	p := row.profile
	some ref in p.source_evidence
	some e in input.evidence
	e.reference == ref
	endswith(e.path, "-e2e.json")
	e.node.plugin_version
	not startswith(e.node.plugin_version, p.endpoint_match.firmware_prefix)
}

violations contains violation("CAT012", p.profile_id, "end-to-end endpoint does not match the profile", e.node.selection.endpoint) if {
	some row in input.profiles
	p := row.profile
	some ref in p.source_evidence
	some e in input.evidence
	e.reference == ref
	endswith(e.path, "-e2e.json")
	ep := e.node.selection.endpoint
	ep != {"stable_id": p.endpoint_match.stable_id_prefix, "firmware": p.endpoint_match.firmware_prefix, "route": p.endpoint_match.route_prefix}
}

violations contains violation("CAT013", p.profile_id, "hosted plug-in profile has no measured claim", p.endpoint_match) if {
	some row in input.profiles
	p := row.profile
	p.endpoint_match.route_prefix in {"aap", "vst3", "clap"}
	not generated(p)
}

profile_present(id) if {
	some row in input.profiles
	row.profile.profile_id == id
}

violations contains violation("CAT014", c.profile_id, "measured claim is absent from the published catalog", source.path) if {
	some source in input.claims
	c := source.claim
	not profile_present(c.profile_id)
}
