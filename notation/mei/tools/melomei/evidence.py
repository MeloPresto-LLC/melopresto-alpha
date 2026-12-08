# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Evidence transport checks; musical validation belongs to the Kernel consumer."""
import json


def read_evidence(element, name):
    if element is None:
        return None
    origin = element.get("origin")
    payload = json.loads(element.text or "")
    if origin not in {"generated", "manual"} or (payload.get("schema") if isinstance(payload, dict) else None) != "melo.chord-evidence.v1":
        raise ValueError("invalid chord evidence carrier")
    generated = payload["naming"]["name"]
    if not generated or (origin == "generated" and generated != name):
        raise ValueError("chord evidence is not bound to its generated name")
    return {"origin": origin, "json": payload}
