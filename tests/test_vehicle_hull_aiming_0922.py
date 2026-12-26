import math
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_vehicle_hull_aiming_0922 import fields, project
from packed_xml import PackedElement, PackedValue, TYPE_ELEMENT, TYPE_STRING


def element(**values):
    return PackedElement(children=[(key.encode(), PackedValue(TYPE_ELEMENT, value)
        if isinstance(value, PackedElement) else PackedValue(TYPE_STRING, str(value).encode()))
        for key, value in values.items()])


class HullAimingTests(unittest.TestCase):
    def test_absence_and_empty_sections_have_distinct_availability(self):
        absent = project(fields(element()))
        yaw = project(fields(element(hull_aiming='')))
        pitch = project(fields(element(hull_aiming=element(pitch=''))))
        self.assertFalse(absent['yaw']['isAvailable'])
        self.assertTrue(yaw['yaw']['isAvailable'])
        self.assertFalse(yaw['pitch']['isAvailable'])
        self.assertTrue(pitch['pitch']['isAvailable'])
        self.assertEqual(pitch['pitch']['wheelsCorrectionSpeed'], 0.)

    def test_resource_float_narrows_before_radians_and_keeps_degree_sign(self):
        root = element(hull_aiming=element(pitch=element(isEnabled='true',
            wheelCorrectionCenterZ='0.1', wheelsCorrectionSpeed='17.123456789',
            wheelsCorrectionAngles=element(pitchMin='-9.123456789', pitchMax='12.123456789'))))
        result = project(fields(root))['pitch']
        f32 = lambda v: struct.unpack('<f', struct.pack('<f', v))[0]
        self.assertTrue(result['isEnabled'])
        self.assertEqual(result['wheelCorrectionCenterZ'], f32(.1))
        self.assertEqual(result['wheelsCorrectionSpeed'], math.radians(f32(17.123456789)))
        self.assertEqual(result['wheelsCorrectionAngles']['pitchMin'], math.radians(f32(-9.123456789)))

    def test_present_zero_speed_is_rejected_while_absence_uses_reader_default(self):
        self.assertEqual(project(fields(element()))['pitch']['wheelsCorrectionSpeed'], 0.)
        for speed in ('0', '-1', 'nan'):
            with self.assertRaises(ValueError):
                project(fields(element(hull_aiming=element(pitch=element(wheelsCorrectionSpeed=speed)))))

    def test_ambiguous_nodes_and_nonboolean_flags_are_rejected(self):
        root = element(hull_aiming=element(pitch=element(isEnabled='maybe')))
        with self.assertRaises(ValueError):
            fields(root)
        root = element(hull_aiming='')
        root.children.append(root.children[0])
        with self.assertRaises(ValueError):
            fields(root)


if __name__ == '__main__':
    unittest.main()
