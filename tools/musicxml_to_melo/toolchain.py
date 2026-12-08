# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Execute explicitly enabled finite pilots through the shared final converter."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile

from .ready_package import _require
from .ready_writer import convert_package
from .romantext_ready import build_package
from .source_manifest import validate_handoff
from .execution_identity import execution_identity
from .finite_cache import cached_result, dependency_key
from .preanalyzed_satb import discover_musicxml_melo_root


def run(manifest_path: Path, output: Path, work_ids=(), *, cache: Path | None = None,
        score_executable: Path | None = None, instrument_catalog: Path | None = None):
    manifest_path, output = Path(manifest_path), Path(output)
    validate_handoff(manifest_path.parent, check_local=True)
    manifest = json.loads(manifest_path.read_text())
    policies = json.loads((manifest_path.parent / 'policy-evidence.json').read_text())
    enabled = {p['id']: p for p in manifest['pilots'] if p['allow_conversion']}
    requested = list(work_ids) or list(enabled)
    _require(requested and len(set(requested)) == len(requested) and set(requested).issubset(enabled), 'runner requires distinct, explicitly enabled finite work IDs')
    output.mkdir(parents=True, exist_ok=True)
    identity = execution_identity(discover_musicxml_melo_root(None))
    normalizer = None
    parser_runtime = None
    range_pilots={name for name in requested if enabled[name].get('selected_decisions',{}).get('empty_span_ranges')=='score-source-metadata'}
    if any(enabled[name]['family'] == 'humdrum-key-analysis' for name in requested):
        from .harmalysis_source import runtime_identity
        parser_runtime = runtime_identity()
    if range_pilots or any(enabled[name]['family'] in ('dcml', 'pop909', 'pop909-cl', 'symbolic-midi') for name in requested):
        _require(score_executable is not None, 'native and MIDI pilots require the Score executable')
        _require(not (range_pilots or any(enabled[name]['family'] == 'dcml' for name in requested)) or instrument_catalog is not None,
                 'DCML native pilots require the source range catalog')
        normalizer = {name: dict(path=str(Path(path).resolve()), sha256=hashlib.sha256(Path(path).read_bytes()).hexdigest())
                      for name, path in [('executable', score_executable), ('catalog', instrument_catalog)] if path is not None}
    model_runtimes = {}
    for name in requested:
        pilot = enabled[name]
        if pilot['family'] == 'augmentednet-musicxml':
            from .augmentednet_ready import runtime_identity
            model_runtimes[name] = runtime_identity(pilot['selected_decisions']['repository'],
                pilot['artifacts'][1]['path'])
    receipts = []
    for identifier in requested:
        pilot = enabled[identifier]
        _require(pilot['family'] in ('romantext', 'dcml', 'hooktheory', 'pop909', 'pop909-cl', 'pop909-hierarchy', 'humdrum-key-analysis', 'tinynotation-json', 'dezrann-quarter', 'jams-roman-score', 'symbolic-musicxml', 'augmentednet-musicxml', 'symbolic-abc', 'symbolic-kern', 'symbolic-musedata', 'symbolic-mei', 'symbolic-midi'), 'source family has no complete adapter in this implementation stage')
        destination = output / identifier
        _require(not destination.exists(), f'pilot output already exists: {destination}')
        frozen = next((p for p in policies['pilots'] if p['work_id'] == pilot.get('policy_work_id')), None)
        source = Path(pilot['artifacts'][0]['path'])
        analysis = Path(pilot['artifacts'][1]['path']) if len(pilot['artifacts']) > 1 else None
        def build(result):
            package = result / 'melo-ready'
            if pilot['family'] == 'romantext':
                document = build_package(source, analysis, package, work_id=pilot.get('policy_work_id', identifier),
                    melody_part=pilot['melody']['part'], policy_version=manifest['policy_version'], frozen=frozen)
            elif pilot['family'] == 'augmentednet-musicxml':
                from .augmentednet_ready import infer, build_package as build_contextual
                prediction = infer(source, result / 'inference',
                    repository=pilot['selected_decisions']['repository'], model=analysis)
                _require(prediction['execution'] == model_runtimes[identifier],
                         'contextual model runtime changed after cache identity capture')
                document = build_contextual(source, result / 'inference/inference.json', package,
                    work_id=identifier, melody_part=pilot['melody']['part'],
                    policy_version=manifest['policy_version'],
                    additional_resources=[dict(id=f'model-resource-{i}',role='source-evidence',path=Path(a['path']))
                        for i,a in enumerate(pilot['artifacts'][1:])])
            elif pilot['family'] in ('symbolic-musicxml','symbolic-abc','symbolic-kern','symbolic-musedata','symbolic-mei','symbolic-midi'):
                from .symbolic_ready import build_package as build_symbolic
                _require(pilot['selected_decisions']['method'] == 'music21-profile-sonority-v1',
                         'symbolic pilot must explicitly select the implemented analysis method')
                normalized=source
                normalization=None
                resources=[]
                ranges=None
                if pilot['family']!='symbolic-musicxml':
                    normalized=result/'source.musicxml'
                    if pilot['family']=='symbolic-midi':
                        from .symbolic_midi import normalize
                        choices=pilot['selected_decisions']
                        normalization=normalize(source,normalized,score_executable,
                            track_parts={int(k):v for k,v in choices['track_parts'].items()},
                            onset_tolerance=choices['onset_tolerance_quarters'],
                            end_tolerance=choices['end_tolerance_quarters'],
                            repeated_note_policy=choices.get('repeated_note_policy','refuse'))
                        _require(normalization['executable_sha256']==normalizer['executable']['sha256'],
                            'MIDI normalizer changed after cache identity capture')
                    else:
                        from .symbolic_source import normalize
                        normalization=normalize(source,normalized,
                            format={'symbolic-abc':'abc','symbolic-kern':'humdrum','symbolic-musedata':'musedata','symbolic-mei':'mei'}[pilot['family']],
                            number=(pilot.get('selection') or {}).get('number'),
                            tie_policy=pilot['selected_decisions'].get('tie_policy','strict'),
                            pitch_policy=pilot['selected_decisions'].get('pitch_policy','written'))
                    proof=result/'normalization-receipt.json'
                    proof.write_text(json.dumps(normalization,indent=2)+'\n')
                    resources=[dict(id='original-symbolic-source',role='source-evidence',path=source),
                        dict(id='normalization-receipt',role='source-evidence',path=proof)]
                if identifier in range_pilots:
                    from .native_source import source_ranges
                    ranges,range_proof=source_ranges(normalized,result/'range-preparation',score_executable,instrument_catalog)
                    _require(all(range_proof['input_hashes'][k]==normalizer[k]['sha256'] for k in ('executable','catalog')),
                        'Score range preparation dependencies changed after cache identity capture')
                    proof=result/'range-preparation/receipt.json'
                    proof.write_text(json.dumps(range_proof,indent=2)+'\n')
                    resources.extend([dict(id='source-range-receipt',role='source-evidence',path=proof),
                        dict(id='source-range-native',role='source-evidence',path=result/'range-preparation/source.mscx'),
                        dict(id='source-range-catalog',role='source-evidence',path=Path(instrument_catalog))])
                document = build_symbolic(normalized, package, work_id=identifier,
                    melody_part=pilot['melody']['part'], policy_version=manifest['policy_version'],
                    melody_staff=pilot['melody'].get('staff'), melody_voice=pilot['melody'].get('voice'),
                    additional_resources=resources,normalization=normalization,empty_span_ranges=ranges)
            elif pilot['family'] == 'dcml':
                from .native_source import normalize
                from .dcml_ready import build_package as build_dcml
                normalized = result / 'source.musicxml'
                normalization = normalize(source, normalized, score_executable)
                _require(normalization['executable_sha256'] == normalizer['executable']['sha256'],
                         'Score executable changed after cache identity capture')
                (result / 'normalization-receipt.json').write_text(json.dumps(normalization, indent=2) + '\n')
                document = build_dcml(normalized, analysis, Path(pilot['artifacts'][3]['path']), package,
                    work_id=identifier, melody_part=pilot['melody']['part'],
                    melody_staff=pilot['melody'].get('staff'), melody_voice=pilot['melody'].get('voice'),
                    policy_version=manifest['policy_version'], notes=Path(pilot['artifacts'][2]['path']),
                    native_source=source, instrument_catalog=instrument_catalog)
                _require(hashlib.sha256(Path(instrument_catalog).read_bytes()).hexdigest() == normalizer['catalog']['sha256'],
                         'source range catalog changed after cache identity capture')
            elif pilot['family'] == 'pop909':
                from .pop909_ready import normalize_performance, build_package as build_pop909
                normalized = result / 'source.musicxml'
                normalization = normalize_performance(source, normalized, score_executable)
                _require(normalization['executable_sha256'] == normalizer['executable']['sha256'],
                         'Score executable changed after cache identity capture')
                (result / 'normalization-receipt.json').write_text(json.dumps(normalization, indent=2) + '\n')
                document = build_pop909(normalized, source, analysis, Path(pilot['artifacts'][2]['path']), package,
                    work_id=identifier, policy_version=manifest['policy_version'], normalization=normalization,
                    beat_path=Path(pilot['artifacts'][3]['path']))
            elif pilot['family'] == 'pop909-cl':
                from .pop909_cl_ready import recover_roles, build_package as build_corrected
                from .pop909_ready import normalize_performance
                recovered = result / 'musical.mid'
                original = Path(pilot['artifacts'][2]['path'])
                choices = pilot['selected_decisions']
                proof = recover_roles(source, original, recovered,
                    shift_quarters=choices['role_join_shift_quarters'],
                    onset_tolerance=choices['role_onset_tolerance_quarters'],
                    end_tolerance=choices['role_end_tolerance_quarters'])
                normalized = result / 'source.musicxml'
                normalization = normalize_performance(recovered, normalized, score_executable)
                _require(normalization['executable_sha256'] == normalizer['executable']['sha256'],
                         'Score executable changed after cache identity capture')
                (result / 'normalization-receipt.json').write_text(json.dumps(normalization, indent=2) + '\n')
                document = build_corrected(normalized, source, original, recovered, analysis, package,
                    work_id=identifier, policy_version=manifest['policy_version'], normalization=normalization,
                    role_proof=proof, additional_resources=[dict(id=f'curation-source-{i}',
                        role='source-evidence', path=Path(a['path'])) for i,a in enumerate(pilot['artifacts'][3:])])
            elif pilot['family'] == 'pop909-hierarchy':
                from .hierarchy_ready import build_package as build_hierarchy
                document = build_hierarchy(source.parent, package, work_id=identifier,
                    policy_version=manifest['policy_version'], time_signature=pilot['selected_decisions']['meter'])
            elif pilot['family'] == 'humdrum-key-analysis':
                from .humdrum_ready import build_package as build_humdrum
                document = build_humdrum(source, package, work_id=identifier,
                    policy_version=manifest['policy_version'], corrections=pilot['selected_decisions'].get('corrections', []),
                    runtime=parser_runtime['path'])
                _require(document['provenance']['parameters']['source_preparation']['parser'] == parser_runtime,
                         'Harmalysis runtime changed after cache identity capture')
            elif pilot['family'] == 'jams-roman-score':
                from .jams_ready import build_package as build_jams
                decision = pilot['selected_decisions']
                document = build_jams(source, analysis, package, work_id=identifier,
                    melody_part=pilot['melody']['part'], policy_version=manifest['policy_version'],
                    chord_annotation=decision['chord_annotation'], key_annotation=decision['key_annotation'],
                    allow_terminal_continuation=decision['allow_terminal_continuation'],
                    additional_resources=[dict(id=f'jams-source-{i}', role='source-evidence', path=Path(a['path']))
                                          for i,a in enumerate(pilot['artifacts'][2:])])
            elif pilot['family'] == 'dezrann-quarter':
                from .dez_ready import build_package as build_dez
                decision = pilot['selected_decisions']
                document = build_dez(source, analysis, package, work_id=identifier,
                    melody_part=pilot['melody']['part'], policy_version=manifest['policy_version'],
                    profile=decision['coordinate_profile'], layer=decision.get('layer'),
                    allow_terminal_continuation=decision['allow_terminal_continuation'],
                    producer_source=Path(pilot['artifacts'][2]['path']))
            elif pilot['family'] == 'tinynotation-json':
                from .goudimel_ready import build_package as build_goudimel
                document = build_goudimel(source, analysis, package, work_id=identifier,
                    psalm_number=pilot['selection']['psalm_number'], policy_version=manifest['policy_version'],
                    published_score=Path(pilot['artifacts'][2]['path']), writer=Path(pilot['artifacts'][3]['path']),
                    extra_resources=[dict(id=f'source-evidence-{i}', role='source-evidence', path=Path(a['path']))
                                     for i,a in enumerate(pilot['artifacts'][4:])])
            else:
                from .hooktheory_ready import build_package as build_hooktheory, select_excerpt
                selected = result / 'excerpt.json'
                selection = select_excerpt(source, pilot['selection']['object_key'], selected)
                selection_path = result / 'release-selection.json'
                selection_path.write_text(json.dumps(selection, indent=2) + '\n')
                document = build_hooktheory(selected, package, work_id=identifier,
                    policy_version=manifest['policy_version'], source_selection=selection_path)
            receipt = convert_package(package, result / (identifier + '.musicxml'))
            _require(receipt['execution'] == identity, 'converter sources changed during the finite run')
            oracle = pilot['notation_oracle']
            notes = document['anchors']['score_map']['notes']
            _require(sum(n['kind'] == 'pitch' for n in notes) == oracle['pitched_notes'], 'pilot pitched-note oracle failed')
            _require(document['anchors']['score_map']['duration'] == {'numerator': oracle['duration_whole_notes'], 'denominator': 1}, 'pilot duration oracle failed')
            if 'harmonic_events' in oracle:
                _require(len(receipt['harmonies']) == oracle['harmonic_events'], 'pilot harmony-count oracle failed')
            receipt.update(work_id=identifier, notation_oracle='structural checks passed; rendered checks separate')
            (result / 'conversion-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        key = dependency_key(dict(pilot=pilot, policy_version=manifest['policy_version'], frozen=frozen,
                                  normalizer=normalizer if identifier in range_pilots or pilot['family'] in ('dcml', 'pop909', 'pop909-cl', 'symbolic-midi') else None,
                                  parser_runtime=parser_runtime if pilot['family'] == 'humdrum-key-analysis' else None,
                                  model_runtime=model_runtimes.get(identifier)), identity)
        with tempfile.TemporaryDirectory(prefix='.pilot-', dir=output) as temporary:
            result = Path(temporary) / identifier
            if cache is None:
                result.mkdir()
                build(result)
                reuse = dict(status='disabled', key=key)
            else:
                reuse = cached_result(cache, key, result, build)
            receipt = json.loads((result / 'conversion-receipt.json').read_text())
            os.replace(result, destination)
            receipts.append(receipt | dict(cache=reuse))
    summary = dict(schema='melopresto.finite-toolchain-run.v1', bulk_conversion=False, works=receipts)
    (output / 'run-receipt.json').write_text(json.dumps(summary, indent=2) + '\n')
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--work', action='append', default=[])
    parser.add_argument('--cache', type=Path, help='Reuse only complete, content-verified finite results')
    parser.add_argument('--score-executable', type=Path)
    parser.add_argument('--instrument-catalog', type=Path)
    args = parser.parse_args()
    result = run(args.manifest, args.output, args.work, cache=args.cache,
                 score_executable=args.score_executable, instrument_catalog=args.instrument_catalog)
    print(json.dumps(dict(works=[w['work_id'] for w in result['works']], result='converted', output=str(args.output)), indent=2))


if __name__ == '__main__':
    main()
