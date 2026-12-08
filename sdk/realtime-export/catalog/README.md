<!--
SPDX-FileCopyrightText: 2026 Jim Plamondon
SPDX-License-Identifier: Apache-2.0
-->

# Receiver catalog publication

The catalog is a JSON (JavaScript Object Notation) array of the existing [receiver profiles](../profiles/README.md). Those individual files remain the source of truth. JSON Schema checks their structure; Rego rules, executed by OPA (Open Policy Agent), check relationships between profiles, control mappings, claims and evidence. These checks run during publication and build verification, outside the Jammer's performance loop. The application needs no OPA runtime.

## Setup and publication

Use the project's Python virtual environment with the dependencies installed by `tools/bootstrap_python_tools.sh` in the outer MeloPresto workspace. Run the following commands from this repository's root with that environment activated:

```sh
python tools/bootstrap_opa.py --install
python tools/receiver_catalog.py --output build/receiver-catalog/receiver-profiles.json
```

The first command explicitly downloads OPA. The release version, official download addresses and SHA-256 (Secure Hash Algorithm, 256-bit) checksums are pinned in `tools/opa-toolchain.json`. The current platforms are macOS on Apple silicon and Linux on x86-64. The tool is stored outside the repository, under the user's cache directory. `MELO_OPA` can select a preinstalled binary; it must still match the pinned checksum. Updating OPA requires updating and verifying the pins in a reviewed change.

The second command runs the measured-build checks, validates every profile and publishes the array atomically. A failure preserves any previous output. Omitting `--output` validates without publishing. Validation never downloads an engine or resolves a schema over the network; a missing or untrusted engine, an undefined decision, malformed output or a timeout prevents publication.

`tools/check_split_readiness.sh` runs the catalog tests and publication command. The GitHub Actions checks install the pinned engine explicitly, then retain the verified array as the `receiver-catalog` artifact only after the full gate succeeds. The array has the same structure and ordering as the application's bundled receiver profiles. This change does not add online discovery, an app updater or automatic application of downloaded settings.

## Authoring and evidence

Edit hosted synthesizer claims in the conformance kit, then run `sdk/conformance/realtime-export/probe/probe_to_facts.py` to regenerate their profiles. Generation can produce drafts for subsequent measurements. Its `--check` mode requires measured build ties, exact generated-file agreement, JSON Schema and Rego validation; the existing Android release check invokes that mode too. Draft generation cannot bypass publication validation.

Local JSON evidence must name an existing file and a resolvable result or measurement. Generated facts and their citations must agree with the recorded source facts; the existing probe verifier independently checks claims against measurements and build identities. A cited end-to-end result must pass and match the selected build or endpoint. Probe facts may exist without an end-to-end run; the generator includes an end-to-end citation only when the corresponding result is recorded. It does not fabricate a passing result or discard a recorded failure.

Local narrative citations are checked for file existence, not the truth of their prose or heading anchors. External HTTPS (Hypertext Transfer Protocol Secure) citations are retained without fetching or certifying their content. Diagnostic output identifies the affected profile, rule, relation and values. Passing these checks establishes consistency with the recorded evidence; it is not a new physical synth test or certification that a synth aligns its timbre's partials with dynamically changing note pitches.

## Policy rules

| Rule | Publication requirement |
| --- | --- |
| CAT001 — Unique identity | No repeated profile identifiers. |
| CAT002 — Source identity | Filename matches identifier; published profiles are built-in and identifiers and labels are nonblank. |
| CAT003 — Unique facts | No repeated capability domain/key pair. |
| CAT004 — Valid controls | Ranges increase and preferred message rate does not exceed the maximum. |
| CAT005 — Unique control source | Each expression has at most one mapping. |
| CAT006 — Unique destination | Controls in the same scope do not share a destination. |
| CAT007 — Confirmed prerequisite | A control's required capability is confirmed in its profile. |
| CAT008 — Resolvable evidence | Every cited local reference resolves within the repository. |
| CAT009 — Correct evidence subject | Profile facts and end-to-end citations refer to the same profile. |
| CAT010 — Measured facts | Generated facts and their citations agree with recorded facts. |
| CAT011 — Measured identity | Route, plug-in identity and build match the claim. |
| CAT012 — Passing end-to-end evidence | A cited end-to-end result passes, including its checks, and matches the build or endpoint. |
| CAT013 — Hosted claim present | Every hosted plug-in profile has a measured claim. |
| CAT014 — Profile present | Every measured claim has a profile in the published array. |

The existing Rust profile validator remains responsible for runtime invariants. Publication rules provide earlier diagnostics and cross-record checks; they do not define musical behavior or replace output-adapter validation. Adding support for Dynamic Tonality requires actual measurements and explicit schema and policy changes, rather than inferring it from microtuning support.

## Tests

```sh
python -m pytest tools/tests/test_receiver_catalog.py -q
python sdk/conformance/realtime-export/probe/probe_to_facts.py --check
```

The tests evaluate the real Rego policy against the current catalog and deliberate invalid variants. Process-boundary fault injection separately exercises engine failure handling. Successful publication must reproduce the application profile array; unsuccessful publication must preserve the previous bundle.
