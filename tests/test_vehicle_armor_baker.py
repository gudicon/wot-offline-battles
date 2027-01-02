"""Armour export contracts that must not depend on an installed client."""
import base64
import contextlib
import io
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_vehicle_armor_0922 import (
    FLAGS, component_materials, crew_roles, flag, interior, material_kind_ids, track_zones)
from bake_vehicles_0922 import turret_positions
from packed_xml import (
    PackedElement, PackedValue, TYPE_COMPRESSED_STRING, TYPE_ELEMENT, TYPE_STRING)


def text(value):
    return PackedValue(TYPE_STRING, value if isinstance(value, bytes) else str(value).encode())


def element(*rows, value=None):
    return PackedElement(value=None if value is None else text(value), children=[
        (name.encode(), PackedValue(TYPE_ELEMENT, item) if isinstance(item, PackedElement)
         else text(item)) for name, item in rows])


def material(factor, **flags):
    return element(('vehicleDamageFactor', factor), *[
        (key, flags.get(key, 'true')) for key in FLAGS])


class VehicleArmorBakerTests(unittest.TestCase):
    def test_kinds_read_every_armour_name_and_reject_ambiguity(self):
        def kind(identity, name):
            return ('kind', element(('id', identity), ('desc', name)))
        root = element(kind(51, 'armor_1'), kind(52, 'armor_2'))
        # The packer stores base64-shaped names as raw bytes; Tiger I needs this one.
        root.children.append((b'kind', PackedValue(TYPE_ELEMENT, PackedElement(
            value=None, children=[(b'id', text(32)), (b'desc', PackedValue(
                TYPE_COMPRESSED_STRING, base64.b64decode('transmission')))]))))
        self.assertEqual(material_kind_ids(root),
                         {'armor_1': 51, 'armor_2': 52, 'transmission': 32})
        with self.assertRaisesRegex(ValueError, 'ambiguous'):
            material_kind_ids(element(kind(51, 'armor_1'), kind(52, 'armor_1')))

    def test_declared_armour_uses_common_values_and_only_its_local_overrides(self):
        defaults = element(('armor_1', material(1.)),
                           ('gun', material(0., mayRicochet='false')),
                           ('armor_2', material(1.)))
        component = element(('armor', element(
            ('armor_1', 18),
            ('gun', element(('vehicleDamageFactor', 1.), ('useHitAngle', 'false'), value=10)))))
        rows = component_materials(component, defaults, {'armor_1': 51, 'armor_2': 52, 'gun': 70})
        self.assertEqual(set(rows), {'51', '70'})
        self.assertEqual((rows['51']['armor'], rows['51']['may_ricochet']), (18., True))
        self.assertEqual((rows['70']['armor'], rows['70']['vehicle_damage_factor'],
                          rows['70']['may_ricochet'], rows['70']['use_hit_angle']),
                         (10., 1., False, False))

    def test_crew_roles_read_words_which_the_packer_stored_as_base64(self):
        crew = element(('commander', 'gunner loader'), ('driver', ''))
        crew.children.append((b'gunner', PackedValue(
            TYPE_COMPRESSED_STRING, base64.b64decode('radioman'))))
        self.assertEqual(crew_roles(crew), (
            ('commander', 'gunner', 'loader'), ('driver',), ('gunner', 'radioman')))

    def test_flags_read_capitalised_words_which_the_packer_stored_as_base64(self):
        word = PackedValue(TYPE_COMPRESSED_STRING, base64.b64decode('True'))
        root = PackedElement(value=None, children=[(b'useHullZ', word)])
        self.assertIs(flag(root, 'useHullZ'), True)
        self.assertIs(flag(element(('useHullZ', 'false')), 'useHullZ'), False)
        with self.assertRaisesRegex(ValueError, 'invalid flag'):
            flag(element(('useHullZ', 'maybe')), 'useHullZ')

    def test_a_repeated_turret_mount_gives_the_first(self):
        hull = element(('turretPositions', element(('turret', '0 1 2'))),
                       ('turretPositions', element(('turret', '3 4 5'))))
        self.assertEqual(text('0 1 2').value, turret_positions(hull).children[0][1].value)
        with self.assertRaisesRegex(ValueError, 'missing'):
            turret_positions(element())

    def test_a_material_names_its_device_and_damage_channel(self):
        extras = [('extra', 'gunHealth'), ('damageKind', 'auto'),
                  ('chanceToHitByProjectile', .33), ('chanceToHitByExplosion', .25)]
        common = material(0.)
        common.children.extend(element(*extras).children)
        defaults = element(('gun', common), ('surveyingDevice', common))
        rows = component_materials(element(('armor', element(
            ('gun', 10), ('surveyingDevice', element(('damageKind', 'armor'), value=0))))),
            defaults, {'gun': 70, 'surveyingDevice': 71})
        self.assertEqual(rows['70']['critical']['extra'], 'gunHealth')
        self.assertEqual([rows[kind]['critical']['channel'] for kind in ('70', '71')], [0, 0])
        rows = component_materials(element(('armor', element(('gun', 0)))), defaults, {'gun': 70})
        self.assertEqual(rows['70']['critical']['channel'], 1)
        for actual, expected in zip(rows['70']['critical']['chances'], (.33, .25)):
            self.assertAlmostEqual(actual, expected, 6)

    def test_track_zones_need_two_named_driving_wheels(self):
        wheel = lambda name: ('wheel', element(('name', name), ('radius', .3)))
        chassis = lambda names: element(
            ('drivingWheels', names), ('wheels', element(wheel('WD_L0'), wheel('WD_L1'))),
            ('topRightCarryingPoint', '1.0 1.6'), ('bulkHealthFactor', 3.))
        zones = track_zones(chassis('WD_L0 WD_L1'))
        self.assertEqual(zones['bulk_factor'], 3.)
        self.assertGreater(zones['front'], 0.)
        self.assertLess(zones['rear'], 0.)
        with self.assertRaisesRegex(ValueError, 'two driving wheels'):
            track_zones(chassis('WD_L0'))
        repeated = chassis('WD_L0 WD_L1')
        repeated.children.append(repeated.children[0])
        self.assertEqual(track_zones(repeated), zones)

    def test_a_vehicle_without_decoded_interior_gets_no_invented_zones(self):
        roles = (('commander', 'radioman'), ('driver',))
        with contextlib.redirect_stdout(io.StringIO()) as note:
            for vehicle in ('germany:G136_Tiger_131', 'usa:A39_T28'):
                self.assertEqual(interior(vehicle, roles, {}, {}, {}),
                                 (['commander', 'driver'], [], [], []))
        self.assertIn('A39_T28; its retained reconstruction', note.getvalue())

    def test_unknown_or_missing_armour_is_an_error(self):
        defaults, kinds = element(('armor_1', material(1.))), {'armor_1': 51}
        for armour in (element(('armor_9', 5)), element(('armor_1', -1)), element()):
            with self.assertRaises(ValueError):
                component_materials(element(('armor', armour)), defaults, kinds)


if __name__ == '__main__':
    unittest.main()
