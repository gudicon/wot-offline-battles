import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_collision_0922 import (
    HEADER, NO_MODEL, RECORD, broken_models, bsp_records, material_flags, valid_triangle)
from bake_destructible_scene_0922 import scaled_health, world_box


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

    def test_only_a_tree_without_triangles_may_keep_the_never_extended_box(self):
        def tree(count, low, high):
            return struct.pack('<7I6f2I', 0x02505342, 16, 40, 40, count, 1, 0,
                               *[low] * 3, *[high] * 3, 0, 0) + bytes(40 * count + 40)
        largest = struct.unpack('<f', struct.pack('<I', 0x7F7FFFFF))[0]
        self.assertEqual(list(bsp_records(tree(0, largest, -largest))), [])
        for data in (tree(1, largest, -largest), tree(0, 1., -1.)):
            with self.assertRaisesRegex(ValueError, 'bounds'):
                list(bsp_records(data))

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

    def test_only_a_destructible_with_a_collider_has_rubble(self):
        bsmo = dict(
            model_info_items=[dict(type=2, info_index=0), dict(type=0, info_index=0),
                              dict(type=2, info_index=1), dict(type=2, info_index=2)],
            fragile_model_info_items=[dict(destroyed_model_index=1),
                                      dict(destroyed_model_index=NO_MODEL),
                                      dict(destroyed_model_index=2)],
            models_colliders=[dict(bsp_material_kind_begin=value)
                              for value in (0, 1, NO_MODEL, 3)])
        self.assertEqual([broken_models(bsmo, model) for model in range(4)],
                         [(1,), (), (), ()])

    def test_destructible_boxes_and_health_follow_the_placement(self):
        # Row-major native transform: scale 2, a quarter turn and a move.
        transform = (0, 0, -2, 0, 0, 2, 0, 0, 2, 0, 0, 0, 10, 20, 30, 1)
        box = world_box(transform, [0, 0, 0, 2, 1, 4, 73])
        self.assertEqual(box, dict(center=[14., 21., 28.],
                                   half_axes=[[0., 0., -2.], [0., 1., 0.], [4., 0., 0.]]))
        self.assertEqual([scaled_health(scale, 3) for scale in (1., 1.1, .5)], [3, 4, 1])

    def test_invalid_or_collapsed_faces_are_not_collision_surfaces(self):
        self.assertFalse(valid_triangle(((0, 0, 0), (1, 0, 0), (2, 0, 0))))
        self.assertFalse(valid_triangle(((0, 0, 0), (1, 0, 0), (0, float('nan'), 0))))
        self.assertTrue(valid_triangle(((0, 0, 0), (1, 0, 0), (0, 1, 0))))


if __name__ == '__main__':
    unittest.main()
