"""Reference path and full decision evidence survive the independent MEI reader."""
from pathlib import Path
import json
import tempfile
import unittest
from lxml import etree
from melomei.musicxml import parse_melo_musicxml
from melomei.meiwrite import write_mei
from melomei.meiread import read_mei
from melomei.snapshot import build_snapshot
from melomei.reviewio import attach_ready_analysis

ROOT = Path(__file__).resolve().parent.parent


class ReferenceTests(unittest.TestCase):
    def test_work_title_fills_main_title_without_inventing_movement_title(self):
        import validate_mei
        model = parse_melo_musicxml(ROOT / 'fixtures/works/voice-and-piano.melo.musicxml')
        model['work']['work_title'] = 'Just for Today'
        model['work']['movement_title'] = None
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'work-title-only.mei'
            write_mei(model, None, target)
            tree = etree.parse(str(target))
            title = tree.find('.//{http://www.music-encoding.org/ns/mei}titleStmt/{http://www.music-encoding.org/ns/mei}title')
            self.assertEqual(title.text, 'Just for Today')
            self.assertEqual(title.get('corresp'), '#work-title')
            self.assertEqual(validate_mei.validate(target), [])
            restored, review = read_mei(target)
            self.assertIsNone(restored['work']['movement_title'])
            self.assertEqual(restored['work']['work_title'], 'Just for Today')
            self.assertEqual(build_snapshot(model, None), build_snapshot(restored, review))

    def test_explicit_source_range_survives_independent_mei_read(self):
        import validate_mei
        model = parse_melo_musicxml(ROOT / 'fixtures/works/voice-and-piano.melo.musicxml')
        model['parts'][0]['source_range'] = dict(low_key=41, high_key=60)
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'source-range.mei'
            write_mei(model, None, target)
            restored, _ = read_mei(target)
            self.assertEqual(restored['parts'][0].get('source_range'), dict(low_key=41,high_key=60))
            self.assertEqual(validate_mei.validate(target), [])

    def test_empty_extent_uses_kernel_receipt_and_rejects_mismatched_coordinates(self):
        from melomei.extent import extent_hull
        from copy import deepcopy
        model = parse_melo_musicxml(ROOT / 'fixtures/works/voice-and-piano.melo.musicxml')
        part = model['parts'][0]
        part['notes'] = []
        part['states'][0]['parsed']['extent'] = {'lower': [-1, 0], 'upper': [-1, 0]}
        state = dict(at=dict(numerator=0, denominator=1),
            extent=dict(lower=dict(nPer=-1, nGen=0), upper=dict(nPer=-1, nGen=0)),
            pitches={bound:dict(step='D', alter=0, octave=3) for bound in ('lower','upper')})
        review = {'work': {'selected_analysis': {'validation_receipt': {'extent_projections': [
            dict(part='P1', staff=1, states=[state])]}}}}
        self.assertEqual(extent_hull(model, 0, review), (('D', 0, 3), ('D', 0, 3)))
        bad = deepcopy(review)
        bad['work']['selected_analysis']['validation_receipt']['extent_projections'][0]['states'][0]['extent']['lower']['nPer'] = 0
        with self.assertRaisesRegex(ValueError, 'extent projection'):
            extent_hull(model, 0, bad)

    def test_tone_diamond_point_survives_mei_and_a_dropped_point_is_a_difference(self):
        import validate_mei
        model = parse_melo_musicxml(ROOT / 'fixtures/works/melo-synthetic-003.melo.musicxml')
        points = [state['parsed']['tone_diamond'] for part in model['parts'] for state in part['states']]
        self.assertTrue(points)
        self.assertTrue(all(point == {'x': '50', 'y': '-80'} for point in points))
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / 'tone-diamond.mei'
            write_mei(model, None, target)
            self.assertEqual(validate_mei.validate(target), [])
            self.assertEqual(build_snapshot(model, None), build_snapshot(*read_mei(target)))
            text = target.read_text()
            self.assertEqual(text.count('tone-diamond'), len(points))
            dropped = Path(folder) / 'dropped.mei'
            dropped.write_text(text.replace('<jx:tone-diamond x="50" y="-80"/>', '', 1))
            self.assertNotEqual(build_snapshot(model, None), build_snapshot(*read_mei(dropped)))
            misplaced = Path(folder) / 'misplaced.mei'
            tree = etree.parse(str(target))
            jx = 'urn:melopresto:musicxml:5'
            point = tree.find('.//{%s}tone-diamond' % jx)
            state = point.getparent()
            state.remove(point)
            state.insert(0, point)
            tree.write(str(misplaced))
            self.assertNotEqual(validate_mei.validate(misplaced), [])

    def test_voice_and_piano_preserve_three_staves_and_two_parts(self):
        model = parse_melo_musicxml(ROOT / 'fixtures/works/voice-and-piano.melo.musicxml')
        self.assertEqual(len(model['parts']), 3)
        self.assertEqual([(p['source_part'], p['source_staff']) for p in model['parts']],
                         [('P1', 1), ('P2', 1), ('P2', 2)])
        self.assertEqual([len(p['notes']) for p in model['parts']], [2, 2, 2])
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / 'three-staves.mei'
            write_mei(model, None, output)
            self.assertEqual(build_snapshot(model, None), build_snapshot(*read_mei(output)))
            tree = etree.parse(str(output))
            namespace = {'m': 'http://www.music-encoding.org/ns/mei'}
            self.assertEqual(len(tree.xpath('//m:scoreDef/m:staffGrp/m:staffGrp[@symbol="brace"]/m:staffDef', namespaces=namespace)), 2)

    def test_missing_melody_role_does_not_invent_soprano(self):
        path = ROOT / 'fixtures/works/voice-and-piano.melo.musicxml'
        tree = etree.parse(str(path))
        for item in tree.findall('.//{urn:melopresto:musicxml:5}melody-part'):
            item.getparent().remove(item)
        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary) / 'no-role.musicxml'
            tree.write(str(source))
            self.assertIsNone(parse_melo_musicxml(source)['melody_part'])

    def test_complete_decision_history_survives_mei_without_external_inputs(self):
        folder = ROOT / 'fixtures/packages/openscore-lieder-lc6019300'
        source = ROOT / 'fixtures/works/openscore-lieder-lc6019300.melo.musicxml'
        review = attach_ready_analysis(None, folder / 'melo-ready.json',
            folder / 'conversion-receipt.json', source)
        model = parse_melo_musicxml(source)
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / 'analysis.mei'
            write_mei(model, review, output)
            decoded, again = read_mei(output)
            self.assertEqual(review, again)
            self.assertEqual(build_snapshot(model, review), build_snapshot(decoded, again))
            decisions = again['work']['selected_analysis']['manifest']['decisions']
            source_manifest = json.loads((folder / "melo-ready.json").read_text())
            self.assertEqual(decisions, source_manifest["decisions"])
            self.assertGreaterEqual(len(decisions), 10)
            self.assertTrue(any(d["dimension"] == "harmony" for d in decisions))
            self.assertIn("source-analysis", {x["role"] for x in source_manifest["resources"]})
            changed = Path(temporary) / 'changed.musicxml'
            changed.write_bytes(source.read_bytes() + b'\n')
            with self.assertRaisesRegex(ValueError, 'do not match'):
                attach_ready_analysis(None, folder / 'melo-ready.json',
                    folder / 'conversion-receipt.json', changed)

    def test_spelled_reference_and_relative_path_are_independent_carriers(self):
        for work in ('openscore-lieder-lc6019054', 'openscore-lieder-lc6019300'):
            model = parse_melo_musicxml(ROOT / 'fixtures/works' / (work + '.melo.musicxml'))
            self.assertIn('reference_timeline', model)
            timeline = etree.fromstring(model['reference_timeline'].encode())
            self.assertEqual(len(timeline.findall('{urn:melopresto:musicxml:5}initial-pitch')), 1)
            with tempfile.TemporaryDirectory() as folder:
                destination = Path(folder) / 'work.mei'
                write_mei(model, None, destination)
                again, review = read_mei(destination)
                self.assertEqual(build_snapshot(model, None), build_snapshot(again, review))
                self.assertEqual(model['reference_timeline'], again['reference_timeline'])

    def test_absolute_snapshot_source_requires_reanalysis(self):
        with tempfile.TemporaryDirectory() as folder:
            old = Path(folder) / 'old.musicxml'
            old.write_text('<score-partwise xmlns:j="urn:melopresto:musicxml:4"><j:staff-state/></score-partwise>')
            with self.assertRaisesRegex(ValueError, 'version 5'):
                parse_melo_musicxml(old)

    def test_earlier_namespaces_are_unknown(self):
        """The project's earlier namespaces urn:jims:musicxml:5 and urn:jims:mei:1 are not read:
        a document in either is refused exactly as a document in an unknown namespace is."""
        import validate_mei

        def refusal(call):
            try:
                call()
            except ValueError as error:
                return str(error)
            return None

        work = ROOT / 'fixtures/works/openscore-lieder-lc6019054.melo.musicxml'
        source = work.read_text()
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            outcome = {}
            for namespace in ('urn:jims:musicxml:5', 'urn:example:unknown:5'):
                path = folder / 'work.musicxml'
                path.write_text(source.replace('urn:melopresto:musicxml:5', namespace))
                outcome[namespace] = refusal(lambda: parse_melo_musicxml(path))
            self.assertIsNotNone(outcome['urn:jims:musicxml:5'])
            self.assertEqual(outcome['urn:jims:musicxml:5'], outcome['urn:example:unknown:5'])
            current = folder / 'current.mei'
            write_mei(parse_melo_musicxml(work), None, current)
            text = current.read_text()
            for namespace in ('urn:jims:mei:1', 'urn:example:unknown:1'):
                path = folder / 'work.mei'
                path.write_text(text.replace('urn:melopresto:mei:1', namespace))
                outcome[namespace] = (refusal(lambda: read_mei(path)), bool(validate_mei.validate(path)))
            self.assertIsNotNone(outcome['urn:jims:mei:1'][0])
            self.assertTrue(outcome['urn:jims:mei:1'][1])
            self.assertEqual(outcome['urn:jims:mei:1'], outcome['urn:example:unknown:1'])


if __name__ == '__main__':
    unittest.main()
