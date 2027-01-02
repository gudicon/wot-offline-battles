"""Server-frozen turret flights behind the shared client presentation."""
from types import SimpleNamespace as Object
import unittest

import test_rust_own_vehicle  # noqa: F401  Installs the client import path.
from gui.mods.offline_lan_0922.rust_turret import ThrownTurrets


def throw(**changes):
    velocity = [0., 10.5, 3.]
    return dict(dict(
        vehicle_id=2, attitude=[.5, 0., 0.], spin=[.1, 1.5, -2.],
        flight=dict(origin=[1., 2., 3.], velocity=velocity, duration=2.3,
                    segments=[dict(origin=[1., 2., 3.], velocity=velocity, start=0.,
                                   duration=2.3)],
                    contact=[1., 0., 9.9], rest=[1., .25, 9.9],
                    impact_velocity=[0., -12., 3.], energy=76.5, landed=True)), **changes)


class TurretTests(unittest.TestCase):
    def setUp(self):
        self.log = log = []
        self.accepts, self.error = True, None
        case = self

        class Presentation(object):
            def __init__(self, *unused, **also_unused):
                pass

            def prepare_canonical(self, vehicle, row):
                return dict(entity_id=vehicle.id)

            def launch_canonical(self, plan, row, now, elapsed):
                if case.error:
                    raise case.error
                log.append(('launch', plan['entity_id'], row['actor_id'], round(elapsed, 3)))
                return case.accepts

            def advance(self, now):
                log.append(('advance', now))

            def destroy_all(self):
                log.append(('destroy',))

        self.turrets = ThrownTurrets(Object(bigworld=None, math=None), None, Presentation)

    def test_a_flight_waits_for_its_vehicle_and_keeps_its_own_clock(self):
        self.turrets.thrown(throw(), 10.)
        self.turrets.poll(10., lambda identity: None)
        self.accepts = False
        for now in (10.5, 10.6, 11.):
            self.accepts = now == 11.
            self.turrets.poll(now, lambda identity: Object(id=90 + identity))
        self.turrets.poll(12., lambda identity: Object(id=90 + identity))
        self.assertEqual([row for row in self.log if row[0] == 'launch'],
                         [('launch', 92, 2, .5), ('launch', 92, 2, 1.)])
        self.assertEqual(self.log[-1], ('advance', 12.))

    def test_a_failed_presentation_ends_alone_and_every_close_retires_entities(self):
        self.turrets.thrown(throw(), 10.)
        self.error = RuntimeError('native')
        self.turrets.poll(10., lambda identity: Object(id=92))
        self.turrets.poll(11., lambda identity: Object(id=92))
        self.turrets.close()
        self.assertEqual(self.log, [('destroy',), ('destroy',)])

    def test_malformed_flights_are_rejected(self):
        for bad in (None, {}, throw(vehicle_id=0), throw(spin=[1., 2.]),
                    throw(flight=dict(throw()['flight'], landed=False))):
            with self.assertRaises(ValueError):
                self.turrets.thrown(bad, 1.)


if __name__ == '__main__':
    unittest.main()
