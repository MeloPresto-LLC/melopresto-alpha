"""Exact tuplet timing and time-adjacent ties across voice/staff changes."""
from copy import deepcopy
from pathlib import Path
from fractions import Fraction
import tempfile
import unittest
from lxml import etree
from melomei.musicxml import parse_melo_musicxml
from melomei.meiwrite import write_mei
from melomei.meiread import read_mei
from melomei.snapshot import build_snapshot

ROOT = Path(__file__).resolve().parent.parent
M = '{http://www.music-encoding.org/ns/mei}'


class RhythmTests(unittest.TestCase):
    def model(self):
        return parse_melo_musicxml(ROOT / 'fixtures/works/voice-and-piano.melo.musicxml')

    def test_alternating_tremolo_shares_the_written_duration(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'tremolo.mei'
            write_mei(self.model(), None, target)
            expected, _ = read_mei(target)
            tree = etree.parse(str(target))
            first, second = tree.findall('.//' + M + 'layer')[:2]
            pair = etree.Element(M + 'fTrem', unitdur='32')
            for note in list(first):
                note.set('dur', '2')
                pair.append(note)
            first.append(pair)
            single = etree.Element(M + 'bTrem')
            single.append(second[0])
            second.insert(0, single)
            tree.write(str(target))
            actual, _ = read_mei(target)
            def timing(score):
                return [[(n['off'], n['dur']) for n in p['notes']] for p in score['parts']]
            self.assertEqual(timing(expected), timing(actual))

    def test_numbered_ending_preserves_written_measure_order(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'ending.mei'
            write_mei(self.model(), None, target)
            expected, _ = read_mei(target)
            tree = etree.parse(str(target))
            bar = tree.find('.//' + M + 'measure')
            ending = etree.Element(M + 'ending', n='1')
            bar.getparent().replace(bar, ending)
            ending.append(bar)
            tree.write(str(target), encoding='UTF-8')
            actual, _ = read_mei(target)
            self.assertEqual(actual['measures'], expected['measures'])
            self.assertEqual(actual['parts'], expected['parts'])

    def test_grace_chord_and_credits_survive_before_main_attack(self):
        model = self.model()
        model['work'].update(composer='Composer', lyricist='Poet')
        notes = model['parts'][0]['notes']
        grace = deepcopy(notes[0])
        grace.update(grace=True, grace_slash=True, dur='0/1', type='eighth', lyrics=[])
        second = deepcopy(grace)
        second.update(chord=True)
        notes[:0] = [grace, second]
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'grace.mei'
            write_mei(model, None, target)
            tree = etree.parse(str(target))
            group = tree.find('.//' + M + 'graceGrp')
            self.assertEqual(group.get('grace'), 'unacc')
            self.assertIsNone(group.get('attach'))
            self.assertEqual(len(group.find(M + 'chord').findall(M + 'note')), 2)
            for role in ('composer', 'lyricist'):
                credit = tree.find('.//' + M + 'respStmt/' + M + f'persName[@role="{role}"]')
                self.assertEqual(credit.text, model['work'][role])
            decoded, _ = read_mei(target)
            self.assertEqual(decoded['work'], model['work'])
            self.assertTrue(all(n['grace_slash'] and Fraction(n['dur']) == 0
                                for n in decoded['parts'][0]['notes'][:2]))

    def test_short_written_notes_and_rests_keep_exact_duration(self):
        import validate_mei
        for denominator in (128, 256, 512, 1024):
            for rest in (False, True):
                with self.subTest(denominator=denominator, rest=rest), tempfile.TemporaryDirectory() as folder:
                    model = self.model()
                    note = model['parts'][0]['notes'][0]
                    if rest:
                        note = deepcopy(note)
                        note.update(rest=True, pitch=None, melo=None, voice='2', lyrics=[])
                        model['parts'][0]['notes'].append(note)
                    note['type'] = str(denominator) + 'th'
                    note['dur'] = str(Fraction(4, denominator))
                    target = Path(folder) / 'short.mei'
                    write_mei(model, None, target)
                    decoded, _ = read_mei(target)
                    actual = next(n for n in decoded['parts'][0]['notes'] if n['rest'] == rest)
                    self.assertEqual(actual['type'], note['type'])
                    self.assertEqual(Fraction(actual['dur']), Fraction(4, denominator))
                    self.assertEqual(validate_mei.validate(target), [])

    def test_clef_inside_first_voice_note_uses_an_exact_other_voice_position(self):
        model = self.model()
        notes = model['parts'][0]['notes']
        first, second = deepcopy(notes[0]), deepcopy(notes[1])
        first.update(voice='2', dur='1/2', type='eighth')
        second.update(voice='2', off='1/2', dur='1/2', type='eighth')
        notes.extend([first, second])
        model['parts'][0]['clef_changes'] = [dict(measure=0, off='1/2', sign='F', line=4, octave_change=0)]
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'polyphonic-clef.mei'
            write_mei(model, None, target)
            decoded, _ = read_mei(target)
            self.assertEqual(decoded['parts'][0]['clef_changes'], model['parts'][0]['clef_changes'])

    def test_cross_staff_voice_keeps_one_layer_and_original_note_ids(self):
        import validate_mei
        model = self.model()
        upper, lower = model['parts'][1:3]
        self.assertEqual(upper['source_part'], lower['source_part'])
        moved = deepcopy(upper['notes'][-1])
        upper['notes'][0].update(dur='1/2', type='eighth')
        upper['notes'][1].update(off='1/2', dur='1/2', type='eighth')
        moved['chord'] = False
        lower['notes'].append(moved)
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'cross-staff.mei'
            write_mei(model, None, target)
            tree = etree.parse(str(target))
            node = tree.xpath('//*[local-name()="note" and @xml:id="n-P2-s2-3"]')[0]
            self.assertEqual(node.get('staff'), '3')
            group = tree.find('.//' + M + 'staffGrp/' + M + 'staffGrp')
            self.assertIsNotNone(group.find(M + 'label'))
            self.assertEqual(group.findall('.//' + M + 'staffDef/' + M + 'label'), [])
            self.assertEqual(node.getparent().getparent().get('n'), '2')
            decoded, _ = read_mei(target)
            self.assertEqual(build_snapshot(model, None), build_snapshot(decoded, None))
            self.assertEqual(validate_mei.validate(target), [])

    def test_voice_identity_does_not_change_when_other_voices_are_absent(self):
        model = self.model()
        first = model['parts'][0]['notes'][0]
        first['voice'] = '4'
        second = model['parts'][0]['notes'][1]
        second['m'] = 1
        second['off'] = '0/1'
        second['voice'] = '2'
        returning = deepcopy(first)
        returning['m'] = 1
        model['parts'][0]['notes'].append(returning)
        model['measures'].append(deepcopy(model['measures'][0]))
        model['measures'][1]['number'] = '2'
        model['_measure_starts'].append('2/1')
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'voice-gaps.mei'
            write_mei(model, None, target)
            tree = etree.parse(str(target))
            first_native = tree.xpath('//*[local-name()="note" and @xml:id="n-P1-1"]')[0]
            returning_native = tree.xpath('//*[local-name()="note" and @xml:id="n-P1-3"]')[0]
            self.assertEqual(first_native.getparent().get('n'), returning_native.getparent().get('n'))

    def test_clef_inside_tuplet_does_not_split_the_rhythmic_group(self):
        model = self.model()
        original = model['parts'][0]['notes']
        triplet = []
        for i in range(3):
            n = deepcopy(original[0])
            at = Fraction(i, 3)
            n.update(off=f'{at.numerator}/{at.denominator}', dur='1/3', type='eighth', timing_ratio='2/3',
                     tuplet_start=i == 0, tuplet_stop=i == 2)
            triplet.append(n)
        model['parts'][0]['notes'] = triplet + original[1:]
        model['parts'][0]['clef_changes'] = [dict(measure=0, off='1/3', sign='F', line=4, octave_change=0)]
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'clef-in-tuplet.mei'
            write_mei(model, None, target)
            tree = etree.parse(str(target))
            groups = tree.findall('.//' + M + 'tuplet')
            self.assertEqual(len(groups), 1)
            self.assertEqual(len(groups[0].findall(M + 'note')), 3)
            self.assertIsNotNone(groups[0].find(M + 'clef'))
            self.assertEqual(build_snapshot(model, None), build_snapshot(*read_mei(target)))

    def test_standard_double_and_triple_accidentals_keep_exact_meaning(self):
        import validate_mei
        for alteration, token in ((2, 'ss'), (-2, 'ff'), (3, 'ts'), (-3, 'tf')):
            with self.subTest(alteration=alteration), tempfile.TemporaryDirectory() as folder:
                model = self.model()
                model['parts'][0]['notes'][0]['pitch'][1] = alteration
                target = Path(folder) / 'accidentals.mei'
                write_mei(model, None, target)
                node = etree.parse(str(target)).find('.//' + M + 'note')
                self.assertEqual(node.get('accid.ges'), token)
                decoded, _ = read_mei(target)
                self.assertEqual(decoded['parts'][0]['notes'][0]['pitch'][1], alteration)
                self.assertEqual(validate_mei.validate(target), [])

    def test_written_accidental_variants_use_mei_defined_alterations(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'written-accidental.mei'
            write_mei(self.model(), None, target)
            tree = etree.parse(str(target))
            node = tree.find('.//' + M + 'note')
            node.attrib.pop('accid.ges', None)
            for token, expected in (('ss', 2), ('x', 2), ('xs', 3), ('sx', 3), ('ts', 3), ('tf', -3), ('n', None)):
                node.set('accid', token)
                tree.write(str(target))
                decoded, _ = read_mei(target)
                self.assertEqual(decoded['parts'][0]['notes'][0]['pitch'][1], expected)

    def test_triplets_keep_exact_offsets_and_written_duration(self):
        tree = etree.parse(str(ROOT / 'fixtures/works/voice-and-piano.melo.musicxml'))
        measure = tree.find('part/measure')
        measure.find('attributes/divisions').text = '3'
        template = deepcopy(measure.find('note'))
        for note in measure.findall('note'):
            measure.remove(note)
        for index in range(6):
            note = deepcopy(template)
            note.find('duration').text = '1'
            note.find('type').text = 'eighth'
            tm = etree.SubElement(note, 'time-modification')
            etree.SubElement(tm, 'actual-notes').text = '3'
            etree.SubElement(tm, 'normal-notes').text = '2'
            if index % 3 in (0, 2):
                notation = etree.SubElement(note, 'notations')
                etree.SubElement(notation, 'tuplet', type='start' if index % 3 == 0 else 'stop')
            measure.append(note)
        with tempfile.TemporaryDirectory() as folder:
            source, target = Path(folder) / 'source.musicxml', Path(folder) / 'target.mei'
            tree.write(str(source))
            model = parse_melo_musicxml(source)
            write_mei(model, None, target)
            decoded, _ = read_mei(target)
            self.assertEqual([n['off'] for n in decoded['parts'][0]['notes']],
                             ['0/1', '1/3', '2/3', '1/1', '4/3', '5/3'])
            self.assertEqual(build_snapshot(model, None), build_snapshot(decoded, None))
            groups = etree.parse(str(target)).findall('.//' + M + 'tuplet')
            self.assertEqual([len(g) for g in groups], [3, 3])
            # An independent native nested encoding multiplies exact ratios.
            native = etree.parse(str(target))
            group = native.find('.//' + M + 'tuplet')
            first = group[0]
            group.remove(first)
            nested = etree.Element(M + 'tuplet', num='5', numbase='4')
            group.insert(0, nested)
            nested.append(first)
            native.write(str(target))
            decoded, _ = read_mei(target)
            self.assertEqual(Fraction(decoded['parts'][0]['notes'][0]['dur']), Fraction(4, 15))

    def test_tie_crosses_voice_and_staff_but_not_part_or_time(self):
        model = self.model()
        start = model['parts'][1]['notes'][0]
        stop = model['parts'][2]['notes'][1]
        start['tie'] = [True, False]
        stop.update(pitch=deepcopy(start['pitch']), tie=[False, True], voice='2')
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder) / 'tie.mei'
            write_mei(model, None, output)
            tie = etree.parse(str(output)).find('.//' + M + 'tie')
            self.assertEqual(tie.get('startid'), '#n-P2-s1-1')
            self.assertEqual(tie.get('endid'), '#n-P2-s2-2')
            self.assertEqual(build_snapshot(model, None), build_snapshot(*read_mei(output)))
            stop['off'] = '3/2'
            with self.assertRaisesRegex(ValueError, 'tie endpoint'):
                write_mei(model, None, output)
            stop['off'] = '1/1'
            model['parts'][2]['source_part'] = 'different-part'
            with self.assertRaisesRegex(ValueError, 'tie endpoint'):
                write_mei(model, None, output)


if __name__ == '__main__':
    unittest.main()
