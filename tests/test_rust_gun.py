"""Own native gun: server-owned rounds behind stock HUD and trigger guards."""
from types import SimpleNamespace as Object
import unittest

import test_rust_own_vehicle as own
from test_rust_tank import BATTLE, vehicle
from gui.mods.offline_lan_0922.rust_sight import OwnSight
from gui.mods.offline_lan_0922.rust_gun import (
    OwnGun, crew_arms, gun_definition, gunnery_definition)
from gui.mods.offline_lan_0922.rust_target import OwnCondition
from test_rust_critical import crew, modules
from test_rust_target import Vector, impact

NEXT, CURRENT, RELOAD_CLIP, ACTIVATE = 1, 0, 4, 6
STAGES = dict(READY=3, PREPARING=4, COOLDOWN=6, EXHAUSTED=255)


def artefact(name, key, **changes):
    return Object(**dict(dict(
        name=name, id=(11, key), compactDescr=key * 256 + 11, tags=frozenset(), reuseCount=0,
        cooldownSeconds=90., repairAll=False, bonusValue=0., autoactivate=False,
        fireStartingChanceFactor=1.), **changes))


ARTEFACTS = dict((value.id[1], value) for value in (
    artefact('smallRepairkit', 1), artefact('smallMedkit', 2), artefact('handExtinguishers', 3),
    artefact('largeRepairkit', 4, repairAll=True, bonusValue=.1),
    artefact('largeMedkit', 5, repairAll=True, bonusValue=.3),
    artefact('autoExtinguishers', 6, autoactivate=True, fireStartingChanceFactor=.9),
    artefact('lendLeaseOil', 7, enginePowerFactor=1.05),
    artefact('removedRpmLimiter', 8, enginePowerFactor=1.1, engineHpLossPerSecond=1.5)))


def charge(key, uses=1, cooldown_us=0, active=False):
    return dict(id=key, uses=uses, cooldown_us=cooldown_us, active=active)

GUNNERY = dict(
    turret_speed=.7, gun_speed=.6, yaw_limits=None, static_pitch=None,
    minimum_pitch=[[0., -.4], [6.28, -.4]], maximum_pitch=[[0., .1], [6.28, .1]],
    siege=None, dispersion_angle=.006, after_shot=3., after_shot_in_burst=.5, turret_factor=.11, movement_factor=.12,
    rotation_factor=.13, aiming_time=2.3)
IMPACT = dict(kind='ARMOR_PIERCING', caliber=37., damage=30., devices=36., piercing=[46., 39.])

LAUNCH = dict(type='projectile_launch', vehicle_id=1, burst_index=0, burst_count=1)


def shot(key, distance=720.):
    return Object(shell=Object(compactDescr=key, effectsIndex=key % 100, caliber=37.,
                               damage=(30., 36.), type=Object(name='ARMOR_PIERCING')),
                  piercingPower=(46., 39.), speed=400., gravity=9.81, maxDistance=distance)


def gun_state(revision, cycle, remaining=0, ammunition=(27, 13), selected=0, clip=1, burst=None):
    return dict(burst=burst, selected=selected, clip=clip, remaining_us=remaining, reload_us=2000000,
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

    def updateVehicleAmmo(self, vehicle_id, key, quantity, in_clip, seconds):
        self.ammo[key] = (quantity, in_clip)
        if not key or key % 256 == 11:
            self.log.append(('consumable', key >> 8, quantity, in_clip, seconds))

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
        bare = dict((name, 1.) for name in (
            'reload', 'turret_speed', 'gun_speed', 'dispersion', 'aiming_time'))
        self.loadout = dict(ammunition=None, own=dict(bare), perks={}, smoothing={},
                            spotting=dict(view_range=310.),
                            mobility=dict(resistance=.9),
                            repair=dict(device=1.25), level_increase=15., stun_resistance=[.1, 0.],
                            talents=dict(spall=1.2, crew_hit=.8), warnings={},
                            consumables=[ARTEFACTS[key] for key in (1, 2, 3)])
        self.presenter.loadout = self.loadout
        self.world.callback = lambda delay, call: self.callbacks.append(call)
        runtime = Object(
            constants=Object(VEHICLE_MISC_STATUS=Object(LOADER_INTUITION_WAS_USED=9), EQUIPMENT_STAGES=Object(**STAGES), VEHICLE_SETTING=Object(
                ACTIVATE_EQUIPMENT=ACTIVATE, CURRENT_SHELLS=CURRENT, NEXT_SHELLS=NEXT, RELOAD_PARTIAL_CLIP=RELOAD_CLIP)),
            bigworld=self.world, math=Object(Vector3=tuple),
            effect_material_calculation=Object(
                calcSurfaceMaterialNearPoint=lambda *args: Object(effectIdx=1)),
            material_kinds=Object(EFFECT_MATERIALS=('ground', 'stone')),
            vehicles=Object(g_cache=Object(
                shotEffects={1: 'ap', 2: 'he'}, equipments=lambda: ARTEFACTS,
                equipmentIDs=lambda: dict((v.name, k) for k, v in ARTEFACTS.items()))))
        self.gun = self.presenter.gun = OwnGun(
            runtime, self.avatar, self.loadout, Presenter)
        self.burst = (1, 0.)

    def live(self):
        entity = self.ready()
        entity.showShooting = self.show
        entity.typeDescriptor.activeGunShotIndex = 0
        gun = entity.typeDescriptor.gun
        gun.shots, gun.maxAmmo = (shot(101), shot(102, 500.)), 45
        gun.turretYawLimits, gun.shotDispersionAngle = None, .006
        gun.shotDispersionFactors.update(afterShot=3., afterShotInBurst=.5)
        gun.pitchLimits = dict(minPitch=((0., -.4), (6.28, -.4)), maxPitch=((0., .1), (6.28, .1)))
        described = entity.typeDescriptor
        described.optionalDevices = [None, None, None]
        described.hasSiegeMode = False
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
        self.connection.messages.append(dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=time_us, gun_state=state)))
        self.session.poll(20.)

    def reloads(self):
        return [value[1:] for value in self.log if value[0] == 'reload']

    def flight(self, identity=5, generation=1, **changes):
        return dict(dict(id=identity, owner_id=7, position=[1., 2., 3.],
                         velocity=[0., 0., 400.], acceleration=[0., -9.81, 0.], age_us=0,
                         round=dict(generation=generation, shell_id=101)), **changes)

    def test_devices_and_crew_scale_full_reloads_and_perks_reach_the_server(self):
        self.loadout['own']['reload'] = .75
        self.loadout['perks'] = dict(intuition=1)
        self.live()
        sent = self.requests('tank_gun')[0][1]['fit']
        self.assertEqual(sent['definition']['reload_us'], 1500000)
        self.assertEqual(sent['definition']['clip_reload_us'], 0)
        self.assertEqual(sent['loader'], dict(intuition=1))

    def test_loader_intuition_shows_a_ready_shell_and_its_stock_notification(self):
        self.armed()
        notices = []
        self.avatar.updateVehicleMiscStatus = lambda *args: notices.append(args)
        self.snapshot(2, gun_state(3, 2, 900000, clip=0))
        self.bridge.vehicle_changeSetting(CURRENT, 102)
        self.answer('tank_gun_setting', intuition=True,
                    gun_state=gun_state(4, 3, selected=1))
        # The old cycle closes before the new shell is shown as loaded.
        self.assertEqual(self.reloads()[-2:], [(0., 2.), (0., 2.)])
        self.assertEqual((self.avatar.current, self.avatar.reloading), (102, False))
        self.assertEqual(notices, [(self.presenter.entity_id, 9, 0, (0.,))])
        self.bridge.vehicle_changeSetting(CURRENT, 101)
        self.answer('tank_gun_setting', intuition=False,
                    gun_state=gun_state(5, 4, 2000000, clip=0))
        self.assertEqual(len(notices), 1)

    def test_mounted_descriptor_is_sent_once_and_unlocks_only_after_the_server_answers(self):
        self.live()
        request = self.requests('tank_gun')
        self.assertEqual(len(request), 1)
        fit = request[0][1]['fit']
        self.assertEqual((fit['definition'], fit['class_tag']), (dict(
            shells=[dict(id=101, ammunition=27, speed=400., gravity=9.81, max_distance=720.,
                         impact=IMPACT),
                    dict(id=102, ammunition=13, speed=400., gravity=9.81, max_distance=500.,
                         impact=IMPACT)],
            selected=0, clip_size=1, reload_us=2000000, clip_reload_us=0,
            burst=dict(count=1, interval_us=0)), 'mediumTank'))
        descriptor = self.presenter.entity.typeDescriptor
        for garage, expected, selected in (({101: 5, 999: 7}, [5, 0], 0), ({102: 3}, [0, 3], 1),
                                           ({}, [0, 0], 0)):
            value = gun_definition(descriptor, 1., garage)
            self.assertEqual(([shell['ammunition'] for shell in value['shells']],
                              value['selected']), (expected, selected))
        mounted = ('spotting', 'mobility', 'repair', 'level_increase', 'stun_resistance', 'talents')
        self.assertEqual([fit[name] for name in mounted],
                         [self.loadout[name] for name in mounted])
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
            dict(LAUNCH, shell_id=101, projectile=self.flight(4, 9)),
            dict(LAUNCH, shell_id=101, projectile=self.flight())]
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

    def test_impacts_of_one_round_reach_every_vehicle_with_the_native_shot(self):
        entity, struck = self.armed(), []
        enemy = Object(struck=lambda *args: struck.append(args))
        self.presenter.roster = self.roster({2: enemy, 3: enemy})
        self.avatar.shoot()
        bounce = dict(vehicle_id=2, position=[1., 2., 50.], verdict='ricochet')
        reflected = self.flight(position=[1., 2., 49.], velocity=[0., 300., 0.], age_us=500000)
        hit = dict(vehicle_id=2, position=[1., 300., 49.], verdict='pierced')
        splash = dict(vehicle_id=3, position=[1., 300., 49.], splash=True)
        terminal = dict(self.flight(), outcome='vehicle', age_us=1500000,
                        position=hit['position'], impact=hit, others=[splash])
        self.connection.messages = [
            dict(LAUNCH, shell_id=101, projectile=self.flight()),
            dict(type='projectile_ricochet', ricochet=dict(projectile=reflected, impact=bounce)),
            dict(type='projectile_terminal', terminal=terminal)]
        self.session.poll(21.)
        presenter, native = self.gun.presenter, entity.typeDescriptor.gun.shots[0]
        self.assertEqual(struck, [(bounce, native, 91, True), (hit, native, 91, True),
                                  (splash, native, 91, True)])
        self.assertEqual(presenter.started[1], ((
            entity.typeDescriptor, 0, [1., 2., 49.], [0., 300., 0.], 9.81, 720., 91, 5),
            dict(is_ricochet=True)))
        self.assertEqual(presenter.stopped[0], ((5, [1., 2., 50.]), {}))
        # The vehicle effect replaces the ground explosion and the miss voice.
        self.assertEqual(presenter.stopped[1], ((5, hit['position']), dict(
            explosion=None, missed=False)))

    def roster(self, vehicles, engine_ids=()):
        ids = dict(engine_ids, **{})
        return Object(vehicles=vehicles, engine_id=lambda identity: (
            91 if identity == 1 else ids.get(identity, 0)), poll=lambda now: None,
            begin=lambda session, engine_id: None, update=lambda *args: None,
            close=lambda: None)

    def opponent(self, vehicle_id=92):
        """Join a drawn target and the real own-condition presenter."""
        effects = dict((name, ('stages', name, None)) for name in ('armorHit', 'armorResisted'))
        effects['targetStickers'] = {}
        runtime = self.gun.runtime
        runtime.vehicles.g_cache.shotEffects = {1: effects}
        runtime.math.Vector3 = Vector
        runtime.constants.SHELL_TYPES_INDICES = {'ARMOR_PIERCING': 3}
        runtime.battle_feedback_common = Object(BATTLE_EVENT_TYPE=Object(
            TANKING=4, RECEIVED_DAMAGE=5, RECEIVED_CRIT=6, packCrits=lambda *args: args[0], packDamage=lambda *args: args[0]), NONE_SHELL_TYPE=0)
        avatar, log = self.avatar, self.log
        avatar.terrainEffects = Object(addNew=lambda position, group, *args, **kw: log.append(
            ('own_effect', group, kw['attackerID'], kw['entity_id'], kw['isPlayerVehicle'])))
        avatar.showOwnVehicleHitDirection = lambda *args: log.append(('direction',) + args)
        avatar.onBattleEvents = lambda rows: log.append(
            ('events', [(row['eventType'], row['targetID'], row['details']) for row in rows]))

        def update_health(vehicle, health, reason, crew, respawn):
            log.append(('own_health', health, crew))
            self.health_reason = reason
            if health <= 0:
                # Stock stops the rotator, whose last command still reaches the cell,
                # and enters postmortem before returning.
                avatar.gunRotator.started = False
                self.bridge.vehicle_stopTrackingWithGun(0., 0.)
                self.bridge.setCruiseControlMode(0)
                avatar.inputHandler._AvatarInputHandler__ctrlModeName = 'postmortem'
                avatar.inputHandler._AvatarInputHandler__curCtrl = Object()
        avatar.updateVehicleHealth = update_health
        runtime.constants.DAMAGE_INFO_INDICES = dict(TANKMAN_HIT_AT_SHOT=7, TANKMAN_RESTORED=8)
        avatar.showVehicleDamageInfo = lambda *args: log.append(('damage_info',) + args[:-1])
        self.binding.arena_vehicle_killed = lambda *args: log.append(('killed',) + args)
        self.shooter = None if vehicle_id is None else Object(
            id=vehicle_id, showShooting=lambda *args: log.append(('enemy_muzzle',) + args))
        self.enemy = Object(
            vehicle=self.shooter, position=[0., 0., 50.],
            struck=lambda *args: self.fail('own round expected'),
            rammed=lambda *args: log.append(('target_rammed',) + args))
        self.presenter.roster = self.roster({2: self.enemy}, [(2, vehicle_id or 0)])
        self.presenter.condition = OwnCondition(runtime, avatar, self.binding)
        original = self.binding.create_vehicle

        def create(*args):
            result = original(*args)
            entity = self.world.pending[result]
            entity.health, entity.isCrewActive = 100, True
            entity.typeDescriptor.maxHealth = 100
            commander = Object()
            entity.typeDescriptor.extras = [commander]
            entity.typeDescriptor.extrasDict = dict(
                commanderHealth=commander, fire=Object(isRunningFor=lambda vehicle: False))
            entity.onHealthChanged = lambda *args: log.append(('vehicle_health',) + args)
            entity.set_isCrewActive = lambda old: log.append(('crew', entity.isCrewActive, old))
            return result
        self.binding.create_vehicle = create

    charges = ()

    def condition(self, health, revision, critical=None):
        return dict(id=1, health=health, max_health=100, revision=revision,
                    equipment=list(self.charges),
                    critical=critical or modules())

    def frame(self, time_us, health, revision, before=(), critical=None):
        self.connection.messages = list(before) + [dict(type='snapshot', battle=BATTLE, vehicles=[], vehicle=vehicle(
            time_us=time_us, gun_state=gun_state(2, 1),
            condition=self.condition(health, revision, critical)))]
        self.session.poll(30.)

    def enemy_hit(self, identity, **changes):
        flight = self.flight(identity, owner_id=0)
        hit = impact(vehicle_id=1, **changes)
        # The other tank mounts a gun of its own.
        self.enemy.descriptor = Object(gun=Object(shots=(shot(301), shot(101))))
        return [dict(LAUNCH, vehicle_id=2, shell_id=101, projectile=flight),
                dict(type='projectile_terminal', terminal=dict(
                    flight, outcome='vehicle', age_us=500000, position=hit['position'],
                    impact=hit))]

    def test_enemy_round_is_drawn_from_its_vehicle_and_reports_received_damage(self):
        self.opponent()
        self.armed()
        self.frame(2, 100, 1)
        del self.log[:]
        self.frame(3, 70, 2, self.enemy_hit(8, revision=2))
        started, unused = self.gun.presenter.started[-1]
        self.assertEqual((started[0], started[1], started[-2:]),
                         (self.enemy.descriptor, 1, (92, 8)))
        self.assertEqual(self.muzzles, [])  # The own gun neither flashed nor waited.
        rows = [row for row in self.log if row[0] not in (
            'tracks', 'aim_echo', 'engine_mode', 'overlay')]
        self.assertEqual([row[0] for row in rows], [
            'enemy_muzzle', 'direction', 'own_effect', 'events', 'vehicle_health', 'own_health'])
        self.assertEqual(rows[1][2:], (92, 30, 0, False, False, 91))
        self.assertAlmostEqual(abs(rows[1][1]), 3.14159, 4)
        self.assertEqual(rows[2][1:], ('armorHit', 92, 91, True))
        self.assertEqual(rows[3][1], [(5, 92, 30)])
        self.assertEqual(rows[4][1:], (70, 92, 0))
        # A snapshot older than the impact cannot heal the tank.
        self.frame(4, 100, 1)
        self.assertEqual(self.presenter.entity.health, 70)

    def test_a_received_round_rocks_the_living_hull_and_a_splash_only_a_quarter(self):
        self.opponent()
        self.armed()
        self.gun.runtime.vehicles.g_cache.shotEffects[1]['targetImpulse'] = 8.
        rocked = []
        self.presenter.swinging.rock = lambda entity, direction, impulse: rocked.append(
            (entity, direction, impulse))
        self.frame(2, 100, 1)
        self.frame(3, 90, 2, self.enemy_hit(8, revision=2, health=90))
        self.frame(4, 80, 3, self.enemy_hit(9, revision=3, health=80, splash=True))
        direction = impact()['direction']
        self.assertEqual(rocked, [(self.presenter.entity, direction, impulse)
                                  for impulse in (8., 2.)])
        self.frame(5, 0, 4, self.enemy_hit(10, revision=4, health=0))
        self.frame(6, 0, 4, self.enemy_hit(11, revision=4, health=0, damage=0))
        self.assertEqual(len(rocked), 3)

    def test_losses_slow_the_native_gun_and_fire_reports_its_own_reason(self):
        self.opponent()
        self.armed()
        self.frame(2, 100, 1)
        fit = [row[1] for row in self.log if row[0] == 'targeting'][-1]
        del self.log[:]
        hurt = modules(crew_out=['commanderHealth'], factors=dict(
            modules()['factors'], turret_speed=.5, dispersion=2., aiming_time=3.))
        self.frame(3, 70, 2, self.enemy_hit(8, revision=2, critical=[
            crew('commanderHealth')]), critical=hurt)
        self.frame(4, 70, 2, critical=hurt)
        slow, = [row[1] for row in self.log if row[0] == 'targeting']
        self.assertEqual((slow[2], slow[4], slow[8]), (fit[2] * .5, 2., fit[8] * 3.))
        self.assertIn(('damage_info', 91, 7, 0, 92), self.log)
        direction, = [row for row in self.log if row[0] == 'direction']
        self.assertEqual(direction[4], 1 << 24)
        events, = [row[1] for row in self.log if row[0] == 'events']
        self.assertEqual(events, [(5, 92, 30), (6, 92, 1)])
        del self.log[:]
        burned = dict(vehicle_id=1, cause='fire', damage=70, health=0, revision=3, critical=[])
        self.frame(5, 0, 3, [dict(type='vehicle_critical', generation=9, attacker_id=2, aftermath=burned),
                             dict(type='vehicle_critical', generation=1, attacker_id=2, aftermath=burned)],
                   critical=dict(hurt, factors=modules()['factors']))
        self.assertEqual(self.health_reason, 1)
        self.assertEqual([row for row in self.log if row[0] == 'killed'], [('killed', 91, 92, 1)])
        # Targeting data would restart the stopped rotator of a dead tank.
        self.assertFalse([row for row in self.log if row[0] == 'targeting'])

    def test_consumables_fill_their_slots_and_treat_the_chosen_crewman(self):
        self.opponent()
        entity = self.armed()
        mounted = self.requests('tank_gun')[0][1]['fit']
        self.assertEqual([(kit['id'], kit['kind'], kit['uses'], kit['whole'], kit['automatic'])
                          for kit in mounted['equipment']], [
            (1, 'repairkit', 1, False, False), (2, 'medkit', 1, False, False),
            (3, 'extinguisher', 1, False, False)])
        self.assertEqual(mounted['equipment'][0]['cooldown_us'], 90000000)
        shown = lambda: [row[1:] for row in self.log if row[0] == 'consumable']
        self.charges = [charge(1), charge(2), charge(3)]
        self.frame(2, 100, 1)
        self.frame(3, 100, 1)
        self.assertEqual(shown(), [(1, 1, 3, 0), (2, 1, 3, 0), (3, 1, 3, 0)])
        entity.typeDescriptor.extras[0].name = 'commanderHealth'
        change = self.bridge.vehicle_changeSetting
        change(ACTIVATE, 2)
        change(ACTIVATE, 65536 + 3)
        self.assertEqual([(value['id'], value['selected'], value['generation'])
                          for unused, value in self.requests('tank_equipment')],
                         [(2, 'commanderHealth', 1), (3, None, 1)])
        for bad in (9, 65536 + 2):
            with self.assertRaises(ValueError):
                self.gun.change_setting(ACTIVATE, bad)
        del self.log[:]
        self.answer('tank_equipment', ok=False, code='equipment_not_needed')
        self.assertEqual(self.session.errors, [])
        self.charges = [charge(1, None, 1500000), charge(2, 0, 89000000), charge(3)]
        treated = dict(vehicle_id=1, cause='equipment', damage=0, health=100, revision=2,
                       critical=[crew('commanderHealth', False)])
        self.frame(4, 100, 2, [dict(type='vehicle_critical', generation=1, attacker_id=0, aftermath=treated)])
        self.assertIn(('damage_info', 91, 8, 0, 0), self.log)
        self.assertEqual(shown(), [(1, 1, 6, 2), (2, 0, 255, 0)])
        self.assertFalse([row for row in self.log if row[0] in ('own_health', 'events')])

    def test_a_limiter_is_switched_by_its_key_and_shows_that_it_is_on(self):
        self.loadout['consumables'] = [ARTEFACTS[7], ARTEFACTS[8]]
        self.opponent()
        self.armed()
        self.assertEqual([(kit['kind'], kit['power'], kit['engine_wear'])
                          for kit in self.requests('tank_gun')[0][1]['fit']['equipment']],
                         [('fuel', 1.05, 0.), ('rpm_limiter', 1.1, 1.5)])
        self.charges = [charge(7, None), charge(8, None)]
        self.frame(2, 100, 1)
        change = self.bridge.vehicle_changeSetting
        change(ACTIVATE, 65536 + 8)
        self.charges = [charge(7, None), charge(8, None, active=True)]
        self.frame(3, 100, 1)
        self.frame(4, 100, 1)
        change(ACTIVATE, 8)
        self.assertEqual([(value['id'], value['selected'], value['active'])
                          for unused, value in self.requests('tank_equipment')],
                         [(8, None, True), (8, None, False)])
        self.assertEqual([row[1:] for row in self.log if row[0] == 'consumable'],
                         [(7, 1, 3, 0), (8, 1, 3, 0), (8, 1, 4, 0)])

    def test_empty_slots_keep_every_consumable_on_its_key(self):
        self.loadout['consumables'] = [None, ARTEFACTS[7], None]
        self.opponent()
        self.armed()
        self.assertEqual([kit['id'] for kit in self.requests('tank_gun')[0][1]['fit']['equipment']], [7])
        self.charges = [charge(7, None)]
        self.frame(2, 100, 1)
        self.frame(3, 100, 1)
        self.assertEqual([row[1:] for row in self.log if row[0] == 'consumable'],
                         [(0, 0, 0, 0), (7, 1, 3, 0), (0, 0, 0, 0)])

    def test_ram_reports_both_losses_with_the_ram_reason(self):
        self.opponent()
        self.armed()
        self.frame(2, 100, 1)
        del self.log[:]
        losses = [dict(vehicle_id=identity, armor=16., damage=damage, health=100 - damage,
                       revision=2) for identity, damage in ((1, 20), (2, 17))]
        ram = dict(closing_speed=8., position=[1., 2., 3.], vehicles=losses)
        self.frame(3, 80, 2, [dict(type='vehicle_ram', generation=99, ram=None),
                              dict(type='vehicle_ram', generation=1, ram=ram)])
        rows = [row for row in self.log if row[0] in (
            'target_rammed', 'events', 'vehicle_health', 'own_health')]
        self.assertEqual(rows, [
            ('events', [(5, 92, 20)]), ('vehicle_health', 80, 92, 2), ('own_health', 80, True),
            ('target_rammed', losses[1], [1., 2., 3.], 8., 91, True)])
        self.assertEqual(self.health_reason, 2)
        for broken in (None, dict(ram, vehicles=losses[:1]), dict(ram, position=[1.]),
                       dict(ram, vehicles=[losses[0], dict(losses[1], vehicle_id=3)])):
            with self.assertRaises(ValueError):
                self.presenter.vehicles_rammed(broken)

    def test_blocked_round_shows_published_damage_and_keeps_health(self):
        self.opponent()
        self.armed()
        self.frame(2, 100, 1)
        del self.log[:]
        self.frame(3, 100, 2, self.enemy_hit(
            8, verdict='resisted', damage=0, health=100, revision=2))
        directions = [row for row in self.log if row[0] == 'direction']
        self.assertEqual(directions[0][2:], (92, 30, 0, True, False, 91))
        self.assertIn(('events', [(4, 92, 30)]), self.log)
        self.assertFalse([row for row in self.log if row[0] == 'own_health'])

    def test_own_death_enters_postmortem_once_and_closes_every_input(self):
        self.opponent()
        self.armed()
        self.frame(2, 100, 1)
        del self.log[:]
        self.frame(3, 0, 2, self.enemy_hit(8, health=0, damage=100, revision=2))
        kept = [row for row in self.log if row[0] in (
            'vehicle_health', 'crew', 'own_health', 'killed')]
        self.assertEqual(kept, [('vehicle_health', 0, 92, 0), ('crew', False, True),
                                ('own_health', 0, False), ('killed', 91, 92, 0)])
        requests = len(self.connection.requests)
        self.avatar.moveVehicle(1, True)
        self.assertIs(self.avatar.shoot(), False)
        self.connection.messages = [dict(type='reply', request_id=2, ok=False,
                                         code='tank_destroyed')]
        self.session.poll(31.)
        self.presenter._model_dirty = True  # The wreck model finished loading.
        self.frame(4, 0, 2)
        self.assertEqual(len(self.connection.requests), requests)
        self.assertEqual(self.session.errors, [])
        self.assertFalse(self.avatar.gunRotator.started)
        self.assertFalse(self.presenter._model_dirty)
        self.assertEqual(self.presenter._control_mode, 'postmortem')
        self.assertEqual(len([row for row in self.log if row[0] == 'killed']), 1)
        self.session.close()
        self.assertIsNone(self.presenter.entity)

    def test_damage_from_an_undrawn_vehicle_still_reaches_the_own_health(self):
        self.opponent(None)
        self.armed()
        self.frame(2, 100, 1)
        self.frame(3, 70, 2, self.enemy_hit(8, revision=2))
        self.assertEqual(self.gun.presenter.started, [])
        self.assertEqual(self.presenter.entity.health, 70)

    def test_missing_laying_data_is_not_replaced(self):
        descriptor = self.live().typeDescriptor
        del descriptor.gun.shotDispersionFactors['afterShot']
        with self.assertRaises(KeyError):
            gunnery_definition(descriptor, self.loadout['own'])

    def test_devices_and_crew_lay_each_gun_with_its_own_factors(self):
        self.loadout['own'].update(turret_speed=1.1, gun_speed=1.2, dispersion=.9, aiming_time=.8)
        self.loadout['smoothing'] = dict(
            turret=dict(carriers=['gunner1Health'], factor=.9),
            movement=dict(carriers=['driverHealth', 'commanderHealth'], factor=.8))
        self.opponent()
        self.armed()
        self.frame(2, 100, 1)
        sent = gunnery_definition(self.presenter.entity.typeDescriptor, dict(
            self.loadout['own'], turret_speed=1.5, dispersion=.5))
        self.assertAlmostEqual(sent['turret_speed'], .7 * 1.5)
        self.assertAlmostEqual(sent['dispersion_angle'], .006 * .5)
        self.assertEqual(sent['turret_factor'], .11)

        def published():
            return [row[1] for row in self.log if row[0] == 'targeting'][-1][2:]
        whole = (.7 * 1.1, .6 * 1.2, .9, .11 * .9, .12 * .8, .13, 2.3 * .8)
        for actual, expected in zip(published(), whole):
            self.assertAlmostEqual(actual, expected)
        # The gunner takes his skill along; one conscious carrier keeps the other.
        self.frame(3, 90, 2, critical=modules(crew_out=['commanderHealth', 'gunner1Health']))
        self.assertAlmostEqual(published()[3], .11)
        self.assertAlmostEqual(published()[4], .12 * .8)
        # A stun acts on top of them, and only until it ends.
        stunned = modules()
        stunned['factors'].update(turret_speed=.6, gun_speed=.6, dispersion=1.75, aiming_time=1.5,
                                  bloom_turret=1.5, bloom_movement=1.4, bloom_rotation=1.3)
        self.frame(4, 90, 2, critical=stunned)
        for actual, expected, factor in zip(
                published(), whole, (.6, .6, 1.75, 1.5, 1.4, 1.3, 1.5)):
            self.assertAlmostEqual(actual, expected * factor)
        self.frame(5, 90, 2)
        for actual, expected in zip(published(), whole):
            self.assertAlmostEqual(actual, expected)

    def test_an_artillery_shell_carries_the_client_stun_configuration(self):
        import sys
        import types
        from unittest import mock
        from gui.mods.offline_lan_0922 import rust_gun
        config = dict((key, 1.5) for key in rust_gun.STUN_EFFECTS.values())
        module = types.ModuleType('items.stun')
        module.g_cfg = dict(config, minStunDuration=5.)
        component = Object(**dict((field, .5) for field in rust_gun.STUN_SHELL.values()))
        component.stunDuration = 19.
        descriptor = self.live().typeDescriptor
        shell = descriptor.gun.shots[0].shell
        shell.type = Object(name='HIGH_EXPLOSIVE', explosionRadius=7., explosionDamageFactor=.5,
                            explosionDamageAbsorptionFactor=1.3, explosionEdgeDamageFactor=.15)
        shell.stun = None
        self.assertNotIn('stun', rust_gun._impact(descriptor.gun.shots[0]))
        shell.stun = component
        with mock.patch.dict(sys.modules, {
                'items': types.ModuleType('items'), 'items.stun': module}):
            sent = rust_gun._impact(descriptor.gun.shots[0])['stun']
        self.assertEqual((sent['duration'], sent['radius'], sent['minimum']), (19., .5, 5.))
        self.assertEqual(sent['effects'], dict((name, 1.5) for name in rust_gun.STUN_EFFECTS))

    def test_the_view_circle_and_still_devices_follow_the_server(self):
        entity = self.live()
        entity.typeDescriptor.optionalDevices = [
            Object(name='stereoscope', id=(15, 4)), None, Object(name='deluxRammer', id=(15, 9))]
        calls = []
        self.avatar.syncVehicleAttrs = lambda attrs: calls.append(attrs['circularVisionRadius'])
        self.avatar.updateVehicleOptionalDeviceStatus = lambda *args: calls.append(args)
        self.gun.sight = OwnSight(self.avatar, entity)
        value = dict(view_range=310., stereoscope=False, net=None)
        self.gun.present_sight(value)
        self.assertEqual(calls, [])  # The stock panels fill with the armed gun.
        self.answer('tank_gun', gun_state=gun_state(1, 1, 2000000, clip=0))
        for changes in ({}, dict(view_range=310.4), dict(view_range=387.5, stereoscope=True)):
            self.gun.present_sight(dict(value, **changes))
        self.assertEqual(calls, [310., (91, 4, False), 387.5, (91, 4, True)])
        for broken in (dict(view_range=None), dict(net=1), dict(view_range=-1.)):
            with self.assertRaises(ValueError):
                self.gun.present_sight(dict(value, **broken))

    def test_an_unseen_shooter_leaves_only_its_tracer(self):
        self.armed()
        muzzles = []
        enemy = Object(id=92, _spot_visible=False,
                       showShooting=lambda *args: muzzles.append(args))
        round_ = dict(LAUNCH, shell_id=101, projectile=self.flight(8))
        drawn = Object(vehicle=enemy, descriptor=self.presenter.entity.typeDescriptor)
        self.gun.launched(round_, drawn)
        self.assertEqual((len(self.gun.presenter.started), muzzles), (1, []))
        enemy._spot_visible = True
        self.gun.launched(dict(round_, projectile=self.flight(9)), drawn)
        self.assertEqual((len(self.gun.presenter.started), muzzles), (2, [(1, False)]))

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

    def test_one_trigger_of_a_burst_gun_shows_one_muzzle_and_every_tracer(self):
        self.burst = (3, 0.2)
        self.armed()
        definition = self.requests('tank_gun')[0][1]['fit']['definition']
        self.assertEqual(definition['burst'], dict(count=3, interval_us=200000))
        self.session.poll(12.)
        self.assertIsNone(self.presenter.burst_ray())
        self.avatar.shoot()
        self.connection.messages = [dict(LAUNCH, shell_id=101, burst_count=3,
                                         projectile=self.flight(5))]
        self.answer('tank_fire', gun_state=gun_state(
            3, 1, ammunition=(26, 13), clip=8, burst=dict(next=1, count=3)))
        # The later rounds follow the native ray; a new trigger waits for them.
        ray = dict(origin=(1., 2., 3.), direction=(0., 0., 400.), dispersion_angle=0.02)
        self.assertEqual(self.requests('tank_aim')[-1][1]['trigger'], ray)
        self.assertFalse(self.avatar.waiting)
        self.assertIs(self.gun.shoot(), False)
        self.assertEqual(len(self.requests('tank_fire')), 1)
        self.connection.messages = [
            dict(LAUNCH, shell_id=101, burst_index=index, burst_count=3,
                 projectile=self.flight(5 + index)) for index in (1, 2)]
        self.snapshot(2, gun_state(5, 2, 2000000, (24, 13), clip=6))
        self.assertEqual(len(self.gun.presenter.started), 3)
        self.assertEqual(self.muzzles, [(3, False)])
        self.assertEqual(self.avatar.ammo[101], (24, 6))
        self.assertEqual(self.reloads()[-1], (2., 2.))
        self.assertIsNone(self.presenter.burst_ray())
        self.assertNotIn('trigger', self.requests('tank_aim')[-1][1])

    def test_a_server_crew_gets_the_bare_vehicle_with_the_fixed_bot_kits(self):
        from unittest import mock
        from gui.mods.offline_lan_0922 import rust_gun
        descriptor, levels = self.live().typeDescriptor, []
        with mock.patch.object(rust_gun, 'bare_loadout', lambda vehicles, mounted, level: (
                levels.append(level) or self.loadout)):
            fit, gunnery, profile = crew_arms(
                self.gun.runtime.vehicles, 'modules', descriptor, 75)
        self.assertEqual(levels, [75])
        self.assertEqual(gunnery, GUNNERY)
        self.assertEqual([(kit['id'], kit['kind'], kit['whole'], kit['automatic'])
                          for kit in fit['equipment']], [
            (6, 'extinguisher', False, True), (5, 'medkit', True, False),
            (4, 'repairkit', True, False)])
        self.assertEqual(fit['equipment'][2]['bonus'], .1)
        self.assertEqual(sorted(profile), [
            'armor', 'class_tag', 'desired_range', 'dominant_role', 'fire_range', 'roles'])
        self.assertEqual((fit['selection'], fit['class_tag'], fit['spotting']),
                         ('modules', 'mediumTank', self.loadout['spotting']))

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
            gun_definition(descriptor, 1.)

    def test_missing_penetration_is_not_replaced_and_explosives_carry_their_blast(self):
        gun = Object(burst=(1, 0.), shots=(shot(101),), maxAmmo=5, clip=(1, 0.), reloadTime=2.)
        descriptor = Object(activeGunShotIndex=0, gun=gun)
        shell = gun.shots[0].shell
        shell.type = Object(name='HIGH_EXPLOSIVE', explosionRadius=1.5, explosionDamageFactor=.5,
                            explosionDamageAbsorptionFactor=1.3, explosionEdgeDamageFactor=.15)
        self.assertEqual(gun_definition(descriptor, 1.)['shells'][0]['impact']['explosion'], dict(
            radius=1.5, damage_factor=.5, absorption_factor=1.3, edge_damage_factor=.15))
        del gun.shots[0].piercingPower
        with self.assertRaises((AttributeError, TypeError)):
            gun_definition(descriptor, 1.)


# Inherit the harness, not the parent's already discovered cases.
for _name in [name for name in dir(own.OwnVehicleTests) if name.startswith('test_')]:
    setattr(GunTests, _name, None)


if __name__ == '__main__':
    unittest.main()
