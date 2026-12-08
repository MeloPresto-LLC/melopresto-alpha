"""Positive and adversarial checks of the actual interchange readers."""
from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from lxml import etree as E
from melomei.musicxml import parse_melo_musicxml
from melomei.meiwrite import write_mei
from melomei.meiread import read_mei

ROOT = Path(__file__).resolve().parent.parent
J = '{urn:melopresto:musicxml:5}'

class EvidenceTests(unittest.TestCase):
    def test_transport_and_corruption(self):
        fixture = ROOT / 'fixtures/works/direct-only/generated-chord-evidence.melo.musicxml'
        model = parse_melo_musicxml(fixture)
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / 'evidence.mei'
            write_mei(model, None, output)
            again, _ = read_mei(output)
            self.assertEqual(model['harmony'][0]['chord_evidence'], again['harmony'][0]['chord_evidence'])
            for corruption in ('json', 'origin', 'name', 'duplicate'):
                tree = E.parse(str(fixture))
                proof = tree.find('.//' + J + 'chord-evidence')
                if corruption == 'json': proof.text = '{'
                elif corruption == 'origin': proof.set('origin', 'trusted')
                elif corruption == 'name': proof.getparent().find(J + 'chord-name').text = 'Re5'
                else: proof.addnext(deepcopy(proof))
                bad = Path(directory) / 'bad.musicxml'
                tree.write(str(bad))
                with self.subTest(corruption=corruption), self.assertRaises((ValueError, KeyError)):
                    parse_melo_musicxml(bad)
            tree = E.parse(str(output))
            proof = tree.xpath('//*[local-name()="chord-evidence"]')[0]
            proof.addnext(deepcopy(proof))
            tree.write(str(output))
            with self.assertRaises(ValueError):
                read_mei(output)

if __name__ == '__main__': unittest.main()
