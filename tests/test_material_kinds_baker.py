"""Material metadata exports must preserve packed strings and field identity."""
import base64
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import bake_material_kinds_0922 as baker
import packed_xml as packed


def payload(fields):
    root = packed.PackedElement(children=[(b'kind', packed.PackedValue(
        packed.TYPE_ELEMENT, packed.PackedElement(children=fields)))])
    return packed.write_packed_xml(root)


class MaterialKindsBakerTests(unittest.TestCase):
    def test_packed_base64_words_and_plain_strings_have_the_same_metadata(self):
        for compressed in (False, True):
            fields = [(b'id', packed.PackedValue(packed.TYPE_INTEGER, 17))]
            for key, value in [(b'desc', b'sand'), (b'effect_material', b'sand'),
                               (b'ground_strength', b'firm')]:
                fields.append((key, packed.PackedValue(
                    packed.TYPE_COMPRESSED_STRING if compressed else packed.TYPE_STRING,
                    base64.b64decode(value) if compressed else value)))
            self.assertEqual([dict(id=17, name='sand', ground_strength='firm', effect_material='sand')],
                             baker.records(payload(fields)))

    def test_absent_scalar_values_preserve_original_read_boundaries(self):
        self.assertEqual([dict(id=-1, name='', ground_strength='', effect_material='')],
                         baker.records(payload([])))

    def test_ambiguous_fields_and_wrong_types_do_not_become_valid_identity(self):
        for fields in [
            [(b'id', packed.PackedValue(packed.TYPE_BOOLEAN, True))],
            [(b'id', packed.PackedValue(packed.TYPE_INTEGER, 2**31))],
            [(b'desc', packed.PackedValue(packed.TYPE_INTEGER, 17))],
            [(b'id', packed.PackedValue(packed.TYPE_INTEGER, 1)),
             (b'id', packed.PackedValue(packed.TYPE_INTEGER, 2))],
        ]:
            with self.assertRaises(ValueError):
                baker.records(payload(fields))


if __name__ == '__main__':
    unittest.main()
