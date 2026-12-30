"""Own native gun: server-owned rounds behind stock HUD and trigger guards."""
from types import SimpleNamespace as Object
import unittest

import test_rust_own_vehicle as own
from test_rust_tank import vehicle
from gui.mods.offline_lan_0922.rust_gun import OwnGun, gun_definition

NEXT, CURRENT, RELOAD_CLIP = 1, 0, 4
IMPACT = dict(kind='ARMOR_PIERCING', caliber=37., damage=30., piercing=[46., 39.])


def shot(key, distance=720.):
    return Object(shell=Object(compactDescr=key, effectsIndex=key % 100, caliber=37.,
                               damage=(30., 36.), type=Object(name='ARMOR_PIERCING')),
                  piercingPower=(46., 39.), speed=400., gravity=9.81, maxDistance=distance)


def gun_state(revision, cycle, remaining=0, ammunition=(27, 13), selected=0, clip=1):
    return dict(selected=selected, clip=clip, remaining_us=remaining, reload_us=2000000,
                revision=revision, reload_cycle=cycle, ammunition=list(ammunition), pending=None)


class Presenter:
    def __init__(self, bigworld, math_module, assembler, space_id):
        self.space_id, self.started, self.stopped, self.destroyed = space_id, [], [], 0

    def play_canonical(self, *args, **kwargs):
        self.started.append((args, kwargs))

    def stop_canonical(self, *args, **kwargs):
        self.stopped.append((args, kwargs))

    def destroy(self):
        self.destroyed += 1


StockAvatar = own.Avatar


class Avatar(StockAvatar):
    """#1513's canShoot, two-second refire guard and shot-wait ordering."""
    def __init__(self, log):
        StockAvatar.__init__(self, log)
        self.ammo, self.current = {}, None
        self.reloading = self.guarded = self.waiting = False
        self.gunRotator.dispersionAngle = 0.02
        self.gunRotator.getCurShotPosition = lambda: ((1., 2., 3.), (0., 0., 400.))

    def shoot(self, isRepeat=False):
        if self.current is None or not self.ammo[self.current][0] or self.reloading:
            return
        if self.guarded or self.waiting:
            return
        self.native_shots.append(isRepeat)
        self.bridge.vehicle_shoot()
        self.waiting = self.guarded = True

    def cancelWaitingForShot(self):
        self.waiting = False

    def updateVehicleAmmo(self, vehicle_id, key, quantity, in_clip, unused):
        self.ammo[key] = (quantity, in_clip)

    def updateVehicleSetting(self, vehicle_id, code, value):
        StockAvatar.updateVehicleSetting(self, vehicle_id, code, value)
        if code == CURRENT:
            if value not in self.ammo:
                raise AssertionError('current shell before its ammunition')
            self.current = value

    def updateVehicleGunReloadTime(self, vehicle_id, remaining, duration):
        if self.current is None:
            raise AssertionError('reload before the current shell')
        self.guarded, self.reloading = False, remaining > 0.
        self.log.append(('reload', remaining, duration))


class GunTests(own.OwnVehicleTests):
    def setUp(self):
        # The shared harness builds its Avatar by module name.
        own.Avatar = Avatar
        try:
            own.OwnVehicleTests.setUp(self)
        finally:
            own.Avatar = StockAvatar
        self.callbacks, self.muzzles = [], []
        self.world.callback = lambda delay, call: self.callbacks.append(call)
        runtime = Object(
            constants=Object(VEHICLE_SETTING=Object(
                CURRENT_SHELLS=CURRENT, NEXT_SHELLS=NEXT, RELOAD_PARTIAL_CLIP=RELOAD_CLIP)),
            bigworld=self.world, math=Object(Vector3=tuple),
            effect_material_calculation=Object(
                calcSurfaceMaterialNearPoint=lambda *args: Object(effectIdx=1)),
            material_kinds=Object(EFFECT_MATERIALS=('ground', 'stone')),
            vehicles=Object(g_cache=Object(shotEffects={1: 'ap', 2: 'he'})))
        self.gun = self.presenter.gun = OwnGun(runtime, self.avatar, Presenter)
        self.burst = (1, 0.)

    def live(self):
        entity = self.ready()
        entity.showShooting = self.show
        entity.typeDescriptor.activeGunShotIndex = 0
        gun = entity.typeDescriptor.gun
        gun.shots, gun.maxAmmo = (shot(101), shot(102, 500.)), 45
        gun.reloadTime, gun.clip, gun.burst = 2., (1, 0.), self.burst
        self.presenter.start_controls(True)
        return entity

    def show(self, count, predicted):
        # Stock ignores a canonical shot whose predicted timeout already ran.
        if self.avatar.waiting:
            self.muzzles.append((count, predicted))
            self.avatar.cancelWaitingForShot()

    def requests(self, kind):
        return [(index + 1, value) for index, value in enumerate(self.connection.requests)
                if value['type'] == kind]

    def answer(self, kind, **fields):
        request_id = self.requests(kind)[-1][0]
        self.connection.messages.append(dict(
            type='reply', request_id=request_id, ok=fields.pop('ok', True), **fields))
        self.session.poll(20.)

    def armed(self):
        entity = self.live()
        self.answer('tank_gun', gun_state=gun_state(1, 1, 2000000, clip=0))
        self.snapshot(1, gun_state(2, 1))
        return entity

    def snapshot(self, time_us, state):
        self.connection.messages.append(dict(type='snapshot', vehicle=vehicle(
            time_us=time_us, gun_state=state)))
        self.session.poll(20.)

    def reloads(self):
        return [value[1:] for value in self.log if value[0] == 'reload']

    def flight(self, identity=5, generation=1, **changes):
        return dict(dict(id=identity, owner_id=7, position=[1., 2., 3.],
                         velocity=[0., 0., 400.], acceleration=[0., -9.81, 0.], age_us=0,
                         round=dict(generation=generation, shell_id=101)), **changes)

    def test_mounted_descriptor_is_sent_once_and_unlocks_only_after_the_server_answers(self):
        self.live()
        request = self.requests('tank_gun')
        self.assertEqual(len(request), 1)
        self.assertEqual(request[0][1]['definition'], dict(
            shells=[dict(id=101, ammunition=27, speed=400., gravity=9.81, max_distance=720.,
                         impact=IMPACT),
                    dict(id=102, ammunition=13, speed=400., gravity=9.81, max_distance=500.,
                         impact=IMPACT)],
            selected=0, clip_size=1, reload_us=2000000, clip_reload_us=0))
        self.assertIs(self.avatar.shoot(), False)
        self.answer('tank_gun', gun_state=gun_state(1, 1, 2000000, clip=0))
        self.assertEqual(self.avatar.ammo, {101: (27, 0), 102: (13, 0)})
        self.avatar.shoot()
        self.assertEqual(self.avatar.native_shots, [])  # Stock: still reloading.
        self.snapshot(1, gun_state(1, 1, 900000, clip=0))
        self.snapshot(2, gun_state(2, 1))
        self.assertEqual(self.reloads(), [(2., 2.), (0., 2.)])
        self.avatar.shoot()
        self.assertEqual(self.avatar.native_shots, [False])
        self.assertEqual(self.requests('tank_fire')[0][1]['trigger'], dict(
            origin=(1., 2., 3.), direction=(0., 0., 400.), dispersion_angle=0.02))

    def test_one_trigger_is_one_round_with_tracer_muzzle_reload_and_explosion(self):
        entity = self.armed()
        self.avatar.shoot()
        self.avatar.shoot()
        self.assertEqual(len(self.requests('tank_fire')), 1)
        self.connection.messages = [
            dict(type='projectile_launch', shell_id=101, projectile=self.flight(4, 9)),
            dict(type='projectile_launch', shell_id=101, projectile=self.flight())]
        self.answer('tank_fire', gun_state=gun_state(3, 2, 2000000, (26, 13), clip=0))
        presenter = self.gun.presenter
        self.assertEqual(len(presenter.started), 1)
        self.assertEqual(presenter.started[0][0], (
            entity.typeDescriptor, 0, [1., 2., 3.], [0., 0., 400.], 9.81, 720., 91, 5))
        self.assertEqual(self.muzzles, [(1, False)])
        self.assertFalse(self.avatar.waiting)
        self.assertEqual(self.avatar.ammo[101], (26, 0))
        self.assertEqual(self.reloads()[-1], (2., 2.))
        # A snapshot captured before the round cannot rewind its reload.
        self.snapshot(2, gun_state(2, 1))
        self.assertTrue(self.avatar.reloading)
        self.assertEqual(self.avatar.ammo[101], (26, 0))
        terminal = dict(self.flight(), outcome='hit', age_us=1000000., position=[1., 0., 403.])
        self.connection.messages = [dict(type='projectile_terminal', terminal=terminal)] * 2
        self.session.poll(21.)
        self.assertEqual(presenter.stopped, [((5, [1., 0., 403.]), dict(
            explosion=('ap', 'stone', [0., -9.81, 400.]), missed=True))])

    def test_vehicle_impacts_and_one_ricochet_reach_the_target_with_the_native_shot(self):
        entity, struck = self.armed(), []
        self.presenter.target = Object(
            struck=lambda *args: struck.append(args), poll=lambda now: None, close=lambda: None)
        self.avatar.shoot()
        bounce = dict(position=[1., 2., 50.], verdict='ricochet')
        reflected = self.flight(position=[1., 2., 49.], velocity=[0., 300., 0.], age_us=500000)
        hit = dict(position=[1., 300., 49.], verdict='pierced')
        terminal = dict(self.flight(), outcome='vehicle', age_us=1500000,
                        position=hit['position'], impact=hit)
        self.connection.messages = [
            dict(type='projectile_launch', shell_id=101, projectile=self.flight()),
            dict(type='projectile_ricochet', ricochet=dict(projectile=reflected, impact=bounce)),
            dict(type='projectile_terminal', terminal=terminal)]
        self.session.poll(21.)
        presenter, native = self.gun.presenter, entity.typeDescriptor.gun.shots[0]
        self.assertEqual(struck, [(bounce, native, 91), (hit, native, 91)])
        self.assertEqual(presenter.started[1], ((
            entity.typeDescriptor, 0, [1., 2., 49.], [0., 300., 0.], 9.81, 720., 91, 5),
            dict(is_ricochet=True)))
        self.assertEqual(presenter.stopped[0], ((5, [1., 2., 50.]), {}))
        # The vehicle effect replaces the ground explosion and the miss voice.
        self.assertEqual(presenter.stopped[1], ((5, hit['position']), dict(
            explosion=None, missed=False)))

    def test_server_rejection_releases_the_native_guards_without_closing_the_battle(self):
        self.armed()
        self.avatar.shoot()
        self.assertTrue(self.avatar.guarded)
        self.answer('tank_fire', ok=False, code='gun_shell_changed')
        self.assertFalse(self.avatar.waiting or self.avatar.guarded)
        self.assertEqual(self.session.errors, [])
        self.assertEqual(self.muzzles, [])
        self.avatar.shoot()
        self.assertEqual(len(self.requests('tank_fire')), 2)

    def test_locally_refused_mailbox_cancels_after_stock_starts_waiting(self):
        self.armed()
        self.gun._trigger = 999
        self.avatar.shoot()
        self.assertTrue(self.avatar.waiting)
        self.callbacks.pop()()
        self.assertTrue(self.avatar.waiting)  # The outstanding round owns it.
        self.gun._trigger = None
        self.gun.reject_native_shot_wait()
        self.callbacks.pop()()
        self.assertFalse(self.avatar.waiting or self.avatar.guarded)

    def test_shell_keys_follow_server_state_and_close_the_interrupted_reload(self):
        self.armed()
        self.bridge.vehicle_changeSetting(NEXT, 102)
        self.assertEqual(self.requests('tank_gun_setting')[0][1]['setting'],
                         dict(kind='next_shell', selected=1))
        self.answer('tank_gun_setting', gun_state=gun_state(3, 1))
        self.assertEqual(self.avatar.current, 101)
        self.bridge.vehicle_changeSetting(CURRENT, 102)
        self.answer('tank_gun_setting', gun_state=gun_state(4, 2, 2000000, selected=1, clip=0))
        self.bridge.vehicle_changeSetting(CURRENT, 101)
        self.answer('tank_gun_setting', gun_state=gun_state(5, 3, 2000000, clip=0))
        self.assertEqual(self.avatar.current, 101)
        self.assertEqual(self.reloads()[-3:], [(2., 2.), (0., 2.), (2., 2.)])
        self.avatar.current = 102  # Stock selects locally before the server refuses.
        self.bridge.vehicle_changeSetting(RELOAD_CLIP, 0)
        self.answer('tank_gun_setting', ok=False, code='gun_clip_not_reloadable')
        self.assertEqual(self.avatar.current, 101)
        self.assertEqual(self.session.errors, [])
        with self.assertRaisesRegex(ValueError, 'mounted Rust gun'):
            self.bridge.vehicle_changeSetting(NEXT, 999)

    def test_burst_guns_and_refused_configuration_stay_locked(self):
        self.burst = (3, 0.1)
        self.live()
        self.assertEqual(self.requests('tank_gun'), [])
        self.session.poll(12.)
        self.assertIs(self.avatar.shoot(), False)

    def test_refused_configuration_is_a_session_error(self):
        self.live()
        self.answer('tank_gun', ok=False, code='gun_selection_mismatch')
        self.assertEqual(self.session.errors[-1]['code'], 'gun_selection_mismatch')
        self.assertIs(self.avatar.shoot(), False)

    def test_teardown_retires_visuals_first_and_fences_late_callbacks(self):
        self.armed()
        self.gun.reject_native_shot_wait()
        presenter, count = self.gun.presenter, len(self.reloads())
        self.session.close()
        self.callbacks.pop()()
        self.gun.ended(dict(self.flight(), outcome='hit'))
        self.assertEqual((presenter.destroyed, presenter.stopped), (1, []))
        self.assertEqual(len(self.reloads()), count)

    def test_missing_ballistics_are_not_replaced_with_defaults(self):
        descriptor = Object(activeGunShotIndex=0, gun=Object(
            burst=(1, 0.), shots=(Object(shell=Object(compactDescr=1)),), maxAmmo=5,
            clip=(1, 0.), reloadTime=2.))
        with self.assertRaises(TypeError):
            gun_definition(descriptor)

    def test_missing_penetration_is_not_replaced_and_explosives_carry_their_blast(self):
        gun = Object(burst=(1, 0.), shots=(shot(101),), maxAmmo=5, clip=(1, 0.), reloadTime=2.)
        descriptor = Object(activeGunShotIndex=0, gun=gun)
        shell = gun.shots[0].shell
        shell.type = Object(name='HIGH_EXPLOSIVE', explosionRadius=1.5, explosionDamageFactor=.5,
                            explosionDamageAbsorptionFactor=1.3, explosionEdgeDamageFactor=.15)
        self.assertEqual(gun_definition(descriptor)['shells'][0]['impact']['explosion'], dict(
            radius=1.5, damage_factor=.5, absorption_factor=1.3, edge_damage_factor=.15))
        del gun.shots[0].piercingPower
        with self.assertRaises((AttributeError, TypeError)):
            gun_definition(descriptor)


# Inherit the harness, not the parent's already discovered cases.
for _name in [name for name in dir(own.OwnVehicleTests) if name.startswith('test_')]:
    setattr(GunTests, _name, None)


if __name__ == '__main__':
    unittest.main()
