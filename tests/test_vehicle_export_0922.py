import math
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_vehicles_0922 import Reader, number, vector3
from packed_xml import PackedElement, PackedValue, TYPE_ELEMENT, TYPE_INTEGER, TYPE_STRING, TYPE_VECTOR, TYPE_BOOLEAN


def element(**fields):
    rows = []
    for key, value in fields.items():
        if isinstance(value, PackedElement):
            value = PackedValue(TYPE_ELEMENT, value)
        elif not isinstance(value, PackedValue):
            value = PackedValue(TYPE_INTEGER, value) if isinstance(value, int) else PackedValue(TYPE_STRING, str(value).encode())
        rows.append((key.encode(), value))
    return PackedElement(children=rows)


class VehicleExportTests(unittest.TestCase):
    def test_client_projection_prefers_medium_ground_values_and_preserves_direct_ones(self):
        reader = Reader(None, 'ussr')
        root = element(physics=element(detailed=element(
            engines=element(engine=element(smplEnginePower='58.15046')),
            chassis=element(track=element(grounds=element(
                ground=element(rollingFriction='0.8', medium=element(rollingFriction='0.0966')),
                stone=element(rollingFriction='0.2')))))))
        result = reader.client_physics(root)
        self.assertEqual(result['status'], 'available')
        self.assertEqual(result['engines']['engine'], struct.unpack('<f', struct.pack('<f', 58.15046))[0])
        self.assertEqual(result['chassis']['track']['ground'], struct.unpack('<f', struct.pack('<f', 0.0966))[0])
        self.assertEqual(result['chassis']['track']['stone'], struct.unpack('<f', struct.pack('<f', 0.2))[0])
        self.assertEqual(reader.client_physics(element())['status'], 'unavailable')
        malformed = element(physics=element(detailed=element(
            engines=element(engine=element(power=500)), chassis=element())))
        self.assertEqual(reader.client_physics(malformed)['status'], 'unavailable')

    def test_numeric_encodings_keep_binary_float_scalars_and_vector_samples(self):
        self.assertEqual(number(element(weight=PackedValue(TYPE_VECTOR, struct.pack('<f', 0.125))), 'weight'), 0.125)
        self.assertEqual(vector3(element(terrain=PackedValue(TYPE_VECTOR, struct.pack('<3f', 1, 2, 3))), 'terrain'), [1, 2, 3])
        for value in ['nan', 'inf', 0, -1, PackedValue(TYPE_BOOLEAN, True)]:
            with self.assertRaises(ValueError):
                number(element(weight=value), 'weight')
        with self.assertRaises(ValueError):
            vector3(element(terrain='1 2'), 'terrain')

    def test_exact_reader_units_and_all_turret_slots_are_preserved(self):
        root = element(hull=element(weight=2750), speedLimits=element(forward=32, backward=8),
            chassis=element(track=element(weight=1200, maxLoad=6500, rotationSpeed=48,
                rotationIsAroundCenter=PackedValue(TYPE_BOOLEAN, True), terrainResistance='1 1.2 2.1')),
            engines=element(engine=element(weight=215, power=55)),
            fuelTanks=element(fuel=element(weight=200)), radios=element(radio=element(weight=50)),
            turrets0=element(turret=element(weight=240, guns=element(gun=element(weight=104)))),
            turrets1=element(rear=element(weight=0, guns=element(gun=element(weight=120)))))
        reader = Reader(None, 'ussr')
        reader.load = lambda unused: root
        data = reader.vehicle('test')
        self.assertEqual(data['engines'][0]['power_w'], 40452.5)
        self.assertEqual(data['speed_m_s'], [8.88896, 2.22224])
        self.assertNotEqual(data['speed_m_s'][0], 32 / 3.6)
        self.assertEqual(data['chassis'][0]['rotation_rad_s'], math.radians(48))
        self.assertIs(data['chassis'][0]['rotation_is_around_center'], True)
        self.assertEqual(len(data['turrets']), 2)
        self.assertEqual(data['turrets'][1][0]['mass_kg'], 0)

    def test_shared_turret_uses_its_local_gun_list_without_replacing_mass(self):
        reader = Reader(None, 'ussr')
        common = element(weight=240, guns=element(common=element(weight=100)))
        reader.common['turrets'] = {'turret': PackedValue(TYPE_ELEMENT, common)}
        local = element(guns=element(local=element(weight=200)))
        local.value = PackedValue(TYPE_STRING, b'shared')
        name, resolved = next(reader.components(element(turret=local), 'turrets'))
        self.assertEqual(name, 'turret')
        self.assertEqual(number(resolved, 'weight'), 240)
        from bake_vehicles_0922 import section, entries
        self.assertEqual([name for name, _ in entries(section(resolved, 'guns'))], ['local'])
        self.assertEqual([name for name, _ in entries(section(common, 'guns'))], ['common'])

    def test_unknown_shared_module_cannot_be_replaced_by_the_first_entry(self):
        reader = Reader(None, 'ussr')
        reader.common['engines'] = {'present': PackedValue(TYPE_ELEMENT, element(weight=10, power=20))}
        with self.assertRaises(KeyError):
            list(reader.components(element(missing='shared'), 'engines'))


if __name__ == '__main__':
    unittest.main()
