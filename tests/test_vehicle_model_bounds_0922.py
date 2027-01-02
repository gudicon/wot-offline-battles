import json
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_vehicle_model_bounds_0922 import bounding_radius, loaded_bounds, model_bounds
from packed_xml import PackedElement, PackedValue, TYPE_ELEMENT, TYPE_STRING, write_packed_xml


def element(**fields):
    return PackedElement(children=[(k.encode(), PackedValue(TYPE_ELEMENT, v)
        if isinstance(v, PackedElement) else PackedValue(TYPE_STRING, str(v).encode()))
        for k, v in fields.items()])


class ModelBoundsTests(unittest.TestCase):
    def test_original_loader_and_radius_captures(self):
        fixture = Path(__file__).parent / 'fixtures' / 'model-bounds-native.json'
        for case in json.loads(fixture.read_text())['cases']:
            bounds = loaded_bounds(case['visual'], case['bsp'], bsp_cache_hit=case['bsp_cache_hit'])
            values = bounds[0] + bounds[1] + [bounding_radius(bounds)]
            actual = list(struct.unpack('<7I', struct.pack('<7f', *values)))
            self.assertEqual(actual, case['bits'])

    def test_embedded_bsp_header_and_visual_remain_distinct_from_triangle_bounds(self):
        visual = 'vehicles/test/hull'
        payloads = {
            visual + '.model': write_packed_xml(element(nodelessVisual=visual)),
            visual + '.visual_processed': write_packed_xml(element(
                boundingBox=element(min='-1 -2 -3', max='4 5 6'))),
            visual + '.primitives_processed': b'container',
        }
        class Resources:
            index = payloads
            def read(self, name):
                return payloads[name]
        bsp = struct.pack('<7I6f2I', 0x02505342, 16, 40, 40, 1, 1, 0,
                          -7., -8., -9., 10., 11., 12., 0, 0)
        bsp += struct.pack('<9fHH', 0., 0., 0., 1., 0., 0., 0., 1., 0., 0, 0) + bytes(40)
        with patch('bake_vehicle_model_bounds_0922._sections', return_value={'bsp2': bsp}):
            fresh = model_bounds(Resources(), visual + '.model', bsp_cache_hit=False)
            cached = model_bounds(Resources(), visual + '.model', bsp_cache_hit=True)
        self.assertEqual(fresh['bounds'], [[-1., -2., -3.], [4., 5., 6.]])
        self.assertEqual(cached['bounds'], [[-7., -8., -9.], [10., 11., 12.]])
        # Tortoise's fixed turret: no triangles, so only the Visual box remains.
        largest = struct.unpack('<f', struct.pack('<I', 0x7F7FFFFF))[0]
        empty = struct.pack('<7I6f2I', 0x02505342, 16, 40, 40, 0, 1, 0,
                            *[largest] * 3, *[-largest] * 3, 0, 0) + bytes(40)
        with patch('bake_vehicle_model_bounds_0922._sections', return_value={'bsp2': empty}):
            for hit in (False, True):
                self.assertEqual(model_bounds(Resources(), visual + '.model', bsp_cache_hit=hit)
                                 ['bounds'], [[-1., -2., -3.], [4., 5., 6.]])
        # A separate collision visual changes the producer. Reject it even if
        # an otherwise valid embedded bsp2 is present.
        payloads[visual + '_bsp.visual_processed'] = b'other loader'
        with self.assertRaisesRegex(ValueError, 'separate BSP visual'):
            model_bounds(Resources(), visual + '.model', bsp_cache_hit=False)

    def test_missing_cache_state_and_invalid_boxes_do_not_become_dimensions(self):
        box = [[-1., -2., -3.], [4., 5., 6.]]
        with self.assertRaises(TypeError):
            loaded_bounds(box, box)
        for invalid in ([[0.] * 3], [[2.] * 3, [1.] * 3], [[float('nan')] * 3, [1.] * 3]):
            with self.assertRaises(ValueError):
                loaded_bounds(box, invalid, bsp_cache_hit=True)
        with self.assertRaises(ValueError):
            loaded_bounds(box, box, bsp_cache_hit=1)


if __name__ == '__main__':
    unittest.main()
