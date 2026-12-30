import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_collision_0922 import HEADER, RECORD, bsp_records, material_flags, valid_triangle


class CollisionExportTest(unittest.TestCase):
    def test_v2_preserves_material_index_and_transformed_record_contract(self):
        header = struct.pack('<7I6f2I', 0x02505342, 16, 40, 40, 1, 1, 0,
                             -1, -1, -1, 1, 1, 1, 0, 0)
        triangle = struct.pack('<9fHH', 0, 0, 0, 1, 0, 0, 0, 1, 0, 18816, 0)
        data = header + triangle + bytes(40)
        records = list(bsp_records(data))
        self.assertEqual(records, [(((0., 0., 0.), (1., 0., 0.), (0., 1., 0.)), 18816)])
        self.assertEqual(HEADER.size, 20)
        self.assertEqual(RECORD.size, 44)
        packed = RECORD.pack(*(v for point in records[0][0] for v in point), 19, records[0][1])
        self.assertEqual(struct.unpack_from('<II', packed, 36), (19, 18816))

    def test_v0_and_v2_reject_truncation_or_unknown_layouts(self):
        triangle = struct.pack('<9fHH', 0, 0, 0, 1, 0, 0, 0, 1, 0, 4, 0)
        v0 = struct.pack('<4I', 0x00505342, 1, 1, 1) + triangle
        self.assertEqual(list(bsp_records(v0))[0][1], 4)
        for data in [v0[:-1], struct.pack('<4I', 0x03505342, 1, 1, 1), bytes(16)]:
            with self.assertRaises(ValueError):
                list(bsp_records(data))

    def test_material_flags_select_only_the_faces_of_one_compiled_model(self):
        # #1513 bld000_base: one BSP, and this module owns only index 5.
        self.assertEqual(material_flags([{'material_index': 5, 'flags': 0x4900}]),
                         {5: 0x4900})
        # Rows are matched by index value, not by their order in the table.
        self.assertEqual(material_flags([{'material_index': 1, 'flags': 0x4900},
                                         {'material_index': 0, 'flags': 0x7083}]),
                         {0: 0x7083, 1: 0x4900})
        with self.assertRaises(ValueError):
            material_flags([{'material_index': 0, 'flags': 0},
                            {'material_index': 0, 'flags': 0xff}])

    def test_invalid_or_collapsed_faces_are_not_collision_surfaces(self):
        self.assertFalse(valid_triangle(((0, 0, 0), (1, 0, 0), (2, 0, 0))))
        self.assertFalse(valid_triangle(((0, 0, 0), (1, 0, 0), (0, float('nan'), 0))))
        self.assertTrue(valid_triangle(((0, 0, 0), (1, 0, 0), (0, 1, 0))))


if __name__ == '__main__':
    unittest.main()
