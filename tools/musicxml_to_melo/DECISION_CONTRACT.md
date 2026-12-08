# Frontier artificial-intelligence decision file contract

The pre-analyzed Soprano, Alto, Tenor, and Bass (SATB) converter uses a vendor-neutral three-step file loop: deterministic code emits a decision packet, a frontier artificial-intelligence (AI) host writes a decision response, and deterministic code validates and applies the response before writing MeloPresto-MusicXML.

## Step 1: emit the packet

Run `python -m tools.musicxml_to_melo.cli satb` with either `--manifest` or the `--score`, `--analysis`, and `--work-id` set, plus `--emit-decision-packet PATH`. The resulting `melo.mt-decision-packet.v1` JavaScript Object Notation (JSON) file binds the input hashes, candidate identifiers, exact measure/beat/quarter-note timing, musical context, allowed outcomes, and operational default into `packet_sha256` (Secure Hash Algorithm 256-bit digest).

## Step 2: return the response

The AI host returns `melo.mt-decision-response.v1` with the packet hash, input digest, and exactly one decision for every candidate. Each decision echoes the candidate identifier and exact timing, selects `modulation`, `tonicization`, `ambiguous`, or `insufficient-evidence`, supplies a substantive musical reason, gives confidence from zero through one, records reason codes, and states the requested operational state-change Boolean value.

A decisive result needs evidence for the selected reading but does not need a manufactured argument for an obviously inapplicable losing reading. An `ambiguous` or `insufficient-evidence` result records both surviving readings and at least one reason code so later review can recover why the evidence did not decide the case.

## Step 3: validate and apply

Pass the response file through `--decisions`. Deterministic validation rejects an unexpected schema, stale packet or input hash, missing or extra candidate, duplicate candidate, stale timing, unsupported result class, thin reason, invalid confidence, malformed reading, unresolved result without reasons, or any requested state change inconsistent with the selected result.

Only `modulation` requests a tonal-state change. `tonicization`, `ambiguous`, and `insufficient-evidence` all operate as tonicization with no state change; the original result and its reason remain in the conversion receipt.

The fixed 100-work release may also read its preserved `jims.mt-production-v2-ai-batch.v1` directory. That historical record is validated for complete candidate coverage, result class, evidence, confidence, reason codes, and the same operational mapping, and its file hashes are written into the command receipt. New AI exchanges should use the versioned packet and response files above.
