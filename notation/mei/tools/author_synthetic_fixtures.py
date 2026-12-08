"""Reproduce the three finite, explicitly analyzed MEI fixtures via Melo-Ready.

The author supplies fixture decisions. The shared Kernel supplies every pitch,
extent, tonic-ambit and chord name. This is fixture authoring, not inferred analysis.
Fixture 003 repeats 001's regions without a tuning curve and states a Tone
Diamond point in every staff configuration.
"""
import argparse
from copy import deepcopy
from dataclasses import asdict
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent


def author(core_root, output_root):
    sys.path.insert(0, str(core_root))
    from tools.tests.test_melo_ready_complete import complete_package, decision
    from tools.musicxml_to_melo.ready_time import index_musicxml, rational
    from tools.musicxml_to_melo.ready_kernel import derive
    from tools.musicxml_to_melo.modulation_stack import Context, Candidate, Decision, ModulationHistory
    from tools.musicxml_to_melo.ready_writer import convert_package
    # The Tone Diamond point each fixture's configurations state (None: none).
    tone_diamond = {'001': None, '002': None, '003': dict(x=50.0, y=-80.0)}
    for number in ('001', '002', '003'):
        name = 'melo-synthetic-' + number
        package = output_root / name
        package.mkdir(parents=True, exist_ok=True)
        document = complete_package(package)
        source = (ROOT / 'fixtures/sources' / (name + '.musicxml')).read_bytes()
        exact = index_musicxml(source)
        document['work'].update(id=name, title='Explicit MEI carrier fixture ' + number)
        document['resources'][0]['sha256'] = hashlib.sha256(source).hexdigest()
        document['anchors']['score_map'] = exact.to_json()
        document['roles']['melody_note_ids'] = [n.id for n in exact.notes if n.kind == 'pitch']
        regions = [(0, 'C', 0)] if number == '002' else [(0, 'C', 0), (6, 'A', 5), (8, 'D', 5)]
        canonical = derive(dict(schema='melopresto.melo-ready-diatonic-regions.v1',
            reference_register_policy='preserve-opening-reference-octave', generator_cents=700., period_cents=1200.,
            regions=[dict(id=str(i), at=rational(Fraction(at, 4)), tonic=dict(step=step, alter=0, octave=4),
                          mode_rotation=mode) for i, (at, step, mode) in enumerate(regions)]))
        if tone_diamond[number]:
            for region in canonical['regions']:
                region['configuration']['tone_diamond'] = dict(tone_diamond[number])
        contexts = []
        for region in canonical['regions']:
            config = region['configuration']
            contexts.append(Context('context:' + region['id'],
                json.dumps(region['reference_pitch'], sort_keys=True),
                json.dumps({k: config[k] for k in ('scale', 'collection_rotation', 'embedding')}, sort_keys=True),
                region['mode_name']))
        history = ModulationHistory(contexts[0], complete_work=True)
        document['decisions'] = [decision('opening', 'configuration', rational(Fraction(0)), contexts[0].id)]
        document['tonal_candidates'] = []
        states = []
        for i, (region, context) in enumerate(zip(canonical['regions'], contexts, strict=True)):
            identifier = 'opening' if i == 0 else 'transition:' + str(i)
            if i:
                at = Fraction(regions[i][0], 4)
                history.add_candidate(Candidate(identifier, at, context, ('score',)))
                chosen = decision(identifier, 'tonal', rational(at))
                chosen.update(evaluated_source=contexts[i-1].id, evaluated_destination=context.id, adopt=True, dependencies=[])
                history.select(Decision(identifier, 1, contexts[i-1].id, context.id, at, True,
                    chosen['policy_version'], chosen['reason']))
                document['decisions'].append(chosen)
                document['tonal_candidates'].append(dict(id=identifier, at=rational(at), context=asdict(context), evidence=['score']))
            states.append(dict(at=region['at'], context_id=context.id, decision_id=identifier, configuration=region['configuration']))
        document['configurations'][0]['states'] = states
        document['candidate_stack'] = dict(opening=asdict(contexts[0]), home=None, history=history.candidate_stack())
        reference = canonical['reference_timeline']
        changes = [dict(at=e['at'], n_per=e['interval']['nPer'], n_gen=e['interval']['nGen'],
            decision_id=next('transition:' + str(i) for i, r in enumerate(canonical['regions']) if r['at'] == e['at'])) for e in reference['events']]
        document['reference_timeline'] = dict(initial_pitch=reference['initial'], relative_key_changes=changes)
        # Explicit fixture-only harmonic decisions, including a between-attack change.
        chords = [(Fraction(0), 'C', ('C', 'E', 'G'))] if number == '002' else [
            (Fraction(0), 'C', ('C', 'E', 'G')), (Fraction(7, 8), 'G', ('G', 'B', 'D', 'F')),
            (Fraction(1), 'C', ('C', 'E', 'G')), (Fraction(3, 2), 'A', ('A', 'C', 'E')),
            (Fraction(2), 'D', ('D', 'F', 'A'))]
        document['harmonies'] = []
        if number == '001':
            document['tuning_trajectories'] = [dict(id='fixture-retuning', start=rational(Fraction(0)),
                end=rational(Fraction(1)), staff_id='voice', generator_start_cents=700., generator_end_cents=696.,
                interpolation='cubic-bezier', control_points=[dict(time=.25, value_cents=699.), dict(time=.75, value_cents=697.)],
                decision_id='select-fixture-retuning')]
            document['decisions'].append(decision('select-fixture-retuning', 'tuning', rational(Fraction(0)), 'fixture-retuning'))
        for i, (at, root, members) in enumerate(chords):
            end = chords[i + 1][0] if i + 1 < len(chords) else exact.duration
            identifier = 'harmony:' + str(i)
            pitch = lambda step: dict(step=step, alter=0, octave=4)
            document['harmonies'].append(dict(id=identifier, start=rational(at), end=rational(end),
                decision_id='select:' + identifier, kind='chord', root=pitch(root), bass=pitch(root),
                members=[pitch(m) for m in members], additions=[], omissions=[], application_base=None,
                function=None, source=dict(label='Explicit synthetic ' + root, resource_id='score'),
                observed_note_ids=[n.id for n in exact.notes if n.kind == 'pitch' and n.duration > 0 and n.at < end and n.at + n.duration > at],
                staff_id='voice'))
            document['decisions'].append(decision('select:' + identifier, 'harmony', rational(at), identifier))
        (package / 'score.musicxml').write_bytes(source)
        (package / 'melo-ready.json').write_text(json.dumps(document, indent=2) + '\n')
        receipt = convert_package(package, output_root / (name + '.musicxml'))
        (output_root / (name + '.conversion-receipt.json')).write_text(json.dumps(receipt, indent=2) + '\n')
        print(name, 'authored through the common writer', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--core-root', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    author(args.core_root, args.output)
