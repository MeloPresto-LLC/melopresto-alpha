# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Bind a complete replacement analysis to a preserved previous work revision.

Source adapters perform reanalysis. This transport tool never reapplies old
selected decisions to edited notes and never chooses musical facts itself.
"""

import argparse
from copy import deepcopy
import hashlib
from io import BytesIO
import json
from pathlib import Path
import tempfile
from urllib.parse import unquote
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from .ready_package import _canonical, _local_member, _require, verify_score_package
from .ready_validate import validate_package

PRODUCER = dict(name='Melo-Ready revision binder', version='1')
ANALYSIS_FIELDS = ('anchors', 'roles', 'reference_timeline', 'configurations',
                   'harmonies', 'candidate_stack', 'decisions', 'derivation_policy',
                   'tonal_candidates', 'tuning_trajectories')


def _digest(data):
    return hashlib.sha256(data).hexdigest()


def _snapshot(directory, package):
    """Read declared local artifacts once, checking every captured byte digest."""
    manifest = (directory / 'melo-ready.json').read_bytes()
    _require(_digest(manifest) == package.receipt['package_sha256'], 'package changed during revision')
    files = {'melo-ready.json': manifest}
    for resource in package.document['resources']:
        path = _local_member(directory, resource['uri'])
        name = Path(unquote(resource['uri'])).as_posix()
        _require(name != 'melo-ready.json', 'resource collides with package manifest')
        data = path.read_bytes()
        _require(_digest(data) == resource['sha256'], 'resource changed during revision: ' + resource['id'])
        _require(name not in files or files[name] == data, 'conflicting resource paths')
        files[name] = data
    return files


def _archive(files):
    buffer = BytesIO()
    with ZipFile(buffer, 'w', compression=ZIP_DEFLATED) as archive:
        for name, data in sorted(files.items()):
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.compress_type = ZIP_DEFLATED
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data)
    return buffer.getvalue()


def bind_revision(previous, revised, output, *, reason):
    """Publish a new validated package, keeping both input packages untouched.

Both inputs must be self-contained Melo-Ready packages for the same work and
movement. A new source edition may change notes, timing, roles and decisions.
The replacement must already supply complete selected analysis; a changed
source with old hashes, anchors or unresolved choices fails normal validation.
"""
    previous, revised, output = (Path(p).resolve() for p in (previous, revised, output))
    _require(not output.exists(), 'revision output already exists')
    _require(not any(output.is_relative_to(p) or p.is_relative_to(output) for p in (previous, revised)),
             'revision output must be separate from input packages')
    _require(isinstance(reason, str) and reason.strip(), 'revision requires a reason')
    old, new = validate_package(previous), validate_package(revised)
    _require(all(old.document['work'][key] == new.document['work'][key] for key in ('id', 'movement_id')),
             'revision inputs must identify the same work and movement')
    changed = [key for key in ANALYSIS_FIELDS if _canonical(old.document[key]) != _canonical(new.document[key])]
    _require(old.receipt['score_sha256'] != new.receipt['score_sha256'] or changed,
             'source and selected analysis are unchanged')
    old_files, new_files = _snapshot(previous, old), _snapshot(revised, new)
    prefix = 'revision-' + old.receipt['package_sha256']
    archive_name, receipt_name = prefix + '.zip', prefix + '.json'
    receipt = dict(schema='melopresto.analysis-revision.v1', producer=PRODUCER,
                   reason=reason.strip(), work_id=new.document['work']['id'],
                   movement_id=new.document['work']['movement_id'],
                   previous={key: old.receipt[key] for key in ('package_sha256', 'score_sha256')},
                   revised={key: new.receipt[key] for key in ('package_sha256', 'score_sha256')},
                   replaced_analysis_fields=changed, previous_archive=archive_name,
                   selection_policy='Use the complete replacement analysis; retain previous decisions only as evidence')
    document = deepcopy(new.document)
    additions = [(prefix + '-previous', 'previous-analysis', archive_name, _archive(old_files)),
                 (prefix + '-lineage', 'revision-evidence', receipt_name, (_canonical(receipt) + '\n').encode())]
    for identifier, role, name, data in additions:
        _require(name not in new_files and identifier not in {r['id'] for r in document['resources']},
                 'revision evidence collides with replacement package')
        new_files[name] = data
        document['resources'].append(dict(id=identifier, role=role, uri=name, sha256=_digest(data), producer=PRODUCER))
        document['provenance']['evidence_ids'].append(identifier)
    if PRODUCER not in document['provenance']['tools']:
        document['provenance']['tools'].append(PRODUCER)
    # A list retains lineage already supplied by a replacement package.
    lineage = document['provenance']['parameters'].setdefault('analysis_revisions', [])
    _require(isinstance(lineage, list), 'analysis_revisions must be an evidence identity list')
    lineage.append(prefix + '-lineage')
    new_files['melo-ready.json'] = (json.dumps(document, indent=2, allow_nan=False) + '\n').encode()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.melo-revision-', dir=output.parent) as temporary:
        pending = Path(temporary) / 'package'
        pending.mkdir()
        for name, data in new_files.items():
            target = pending / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        validate_package(pending)
        for directory, package in ((previous, old), (revised, new)):
            checked = verify_score_package(directory)
            _require(checked['package_sha256'] == package.receipt['package_sha256'], 'input changed during revision')
        _require(not output.exists(), 'revision output already exists')
        pending.rename(output)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--previous', type=Path, required=True)
    parser.add_argument('--revised', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--reason', required=True)
    args = parser.parse_args()
    print(json.dumps(bind_revision(args.previous, args.revised, args.output, reason=args.reason), indent=2))


if __name__ == '__main__':
    main()
