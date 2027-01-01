"""Build a Rust tank profile for the modules which the client reports as mounted.

The exact client names the modules of its garage vehicle. Everything else comes
from the same exporters and profile generator as a profile made by hand.
"""
import json
from pathlib import Path
import subprocess
import zipfile

from bake_vehicle_armor_0922 import export as export_armor, material_kind_ids
from bake_vehicle_descriptor_geometry_0922 import descriptor_geometry
from bake_vehicle_geometry_0922 import Resources
from bake_vehicle_hull_aiming_0922 import export as export_hull_aiming
from bake_vehicles_0922 import number, section
from packed_xml import read_packed_xml


def build_profile(client, exports, runtime, environment, generator, selection, directory):
    """Write a new profile of `selection` into `directory` and return its path."""
    if len(selection['turrets']) != 1:
        raise ValueError('a Rust tank profile needs a vehicle with one turret')
    directory = Path(directory).resolve()
    packages = Path(client) / 'res/packages'
    resources = Resources(packages)
    try:
        with zipfile.ZipFile(packages / 'scripts.pkg') as archive:
            # A fresh loader cache: the same state as in the accepted profiles.
            geometry = descriptor_geometry(
                archive, resources, selection['vehicle'], selection['chassis'],
                selection['turrets'][0]['turret'], bsp_cache_hit=False)
            hull_aiming = export_hull_aiming(archive, selection['vehicle'])
    finally:
        resources.close()
    for name, value in (('descriptor-geometry', geometry), ('hull-aiming', hull_aiming),
                        ('selection', selection)):
        (directory / ('tank-%s.json' % name)).write_text(json.dumps(value), encoding='utf-8')
    output = directory / 'tank-profile.json'
    done = subprocess.run(
        [str(Path(generator).resolve()), str(Path(exports).resolve()),
         str(Path(runtime).resolve()), str(output), str(directory / 'tank-selection.json'),
         # An absolute prefix keeps these exports out of the shared directory.
         str(directory / 'tank'), str(Path(environment).resolve())],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=60,
        # A launcher without a console must not open one for every vehicle.
        creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
    if done.returncode:
        raise ValueError('the tank profile generator refused %s: %s' % (
            selection['vehicle'], done.stderr.decode('utf-8', 'replace').strip()))
    return output


def build_target(client, selection, directory):
    """Write the armour of `selection`; a battle's manifest gives it its place."""
    pose = dict.fromkeys(('yaw', 'pitch', 'roll', 'turret_yaw', 'gun_pitch'), 0.)
    identity = dict(client_build='wot-0.9.22.0.1-cn-1513', map='38_mannerheim_line')
    return _write_target(client, dict(
        format='wot-development-target-v1', map_identity=identity,
        state_scope='controlled_development_scenario',
        pose=dict(pose, position=[0., 0., 0.])), selection, directory)


def retarget(client, template, selection, directory):
    """Keep a target's place and orders, but give it the modules of `selection`.

    The server moves both tanks by one profile, so they mount the same modules.
    """
    target = json.loads(Path(template).read_bytes())
    if target.get('format') != 'wot-development-target-v1':
        raise ValueError('a controlled development target is required')
    return _write_target(client, target, selection, directory)


def _write_target(client, target, selection, directory):
    packages = Path(client) / 'res/packages'
    with zipfile.ZipFile(packages / 'misc.pkg') as misc:
        kinds = material_kind_ids(read_packed_xml(misc.read('system/data/material_kinds.xml')))
    mounted = selection['turrets'][0]
    resources = Resources(packages)
    try:
        with zipfile.ZipFile(packages / 'scripts.pkg') as archive:
            common = read_packed_xml(archive.read('scripts/item_defs/vehicles/common/vehicle.xml'))
            armor = export_armor(
                archive, resources, section(common, 'materials'), kinds, selection['vehicle'],
                selection['chassis'], mounted['turret'], mounted['gun'], selection['engine'],
                selection['fuel_tank'], selection['radio'],
                number(section(common, 'miscParams'), 'minFireStartingDamage'))
    finally:
        resources.close()
    target.update(selection=selection, armor=armor)
    output = Path(directory).resolve() / 'target.json'
    output.write_text(json.dumps(target, separators=(',', ':')), encoding='utf-8')
    return output
