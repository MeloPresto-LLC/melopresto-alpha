"""Reject ambiguous or non-JSON values in the analytical evidence carrier."""
import unittest
from lxml import etree
from melomei import JM_NS
from melomei.reviewio import decode_value, encode_value


class ReviewValueTests(unittest.TestCase):
    def decode(self, body):
        return decode_value(etree.fromstring(f'<o xmlns="{JM_NS}">{body}</o>'))

    def test_duplicate_or_missing_member_name_refused(self):
        for body in ('<s n="choice">A</s><s n="choice">B</s>', '<s>A</s>'):
            with self.subTest(body=body), self.assertRaises(ValueError):
                self.decode(body)

    def test_values_cannot_borrow_unrelated_namespace(self):
        with self.assertRaises(ValueError):
            self.decode('<s xmlns="urn:unrelated" n="choice">A</s>')

    def test_invalid_scalar_values_refused(self):
        for body in ('<b n="choice">yes</b>', '<num n="choice">NaN</num>',
                     '<num n="choice">true</num>', '<num n="choice">1e999</num>'):
            with self.subTest(body=body), self.assertRaises(ValueError):
                self.decode(body)

    def test_nonfinite_numbers_cannot_be_written(self):
        for value in (float('nan'), float('inf'), -float('inf')):
            with self.subTest(value=value), self.assertRaises(ValueError):
                encode_value(etree.Element('root'), value)

    def test_nested_candidates_preserve_types_and_order(self):
        value = {'candidates': [{'id': 'first', 'selected': False},
                                {'id': 'second', 'selected': True}],
                 'confidence': 0.5, 'unknown': None, 'revision': 2}
        root = etree.Element('root')
        encode_value(root, value)
        self.assertEqual(decode_value(root[0]), value)


if __name__ == '__main__':
    unittest.main()
