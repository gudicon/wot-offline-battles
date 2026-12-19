import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
import zipfile

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'tools'))
from bake_vehicle_geometry_0922 import Models, Resources, available, bounds_from_bsp, normalize
from packed_xml import PackedElement,PackedValue,TYPE_ELEMENT,TYPE_STRING,TYPE_VECTOR,write_packed_xml


def element(**fields):
    return PackedElement(children=[(k.encode(),PackedValue(TYPE_ELEMENT,v) if isinstance(v,PackedElement)
        else v if isinstance(v,PackedValue) else PackedValue(TYPE_STRING,str(v).encode())) for k,v in fields.items()])


def bsp():
    faces=[(0,0,0,2,0,0,0,3,0),(0,0,0,0,3,0,0,0,4)]
    return struct.pack('<4I',0x00505342,len(faces),1,1)+b''.join(struct.pack('<9fHH',*face,0,0) for face in faces)


class VehicleGeometryExportTests(unittest.TestCase):
    def test_bounds_come_from_authored_bsp_faces_and_preserve_all_axes(self):
        self.assertEqual(bounds_from_bsp(bsp()),([[0.,0.,0.],[2.,3.,4.]],2))
        for invalid in [bsp()[:-1],struct.pack('<4I',0x00505342,0,1,1),
                        struct.pack('<4I',0x00505342,1,1,1)+struct.pack('<9fHH',*[0.]*9,0,0)]:
            with self.assertRaises(ValueError):bounds_from_bsp(invalid)

    def test_visual_visibility_bounds_cannot_replace_missing_collision(self):
        identity=[1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.]
        model=element(nodelessVisual='vehicles/test/hull',visibilityBox=element(min='-99 -99 -99',max='99 99 99'))
        visual=element(node=element(transform=PackedValue(TYPE_VECTOR,struct.pack('<12f',*identity))))
        payloads={'vehicles/test/hull.model':write_packed_xml(model),'vehicles/test/hull.visual_processed':write_packed_xml(visual),
                  'vehicles/test/hull.primitives_processed':b'container'}
        class MemoryResources:
            def read(self,name):return payloads[name]
        with patch('bake_vehicle_geometry_0922._sections',return_value={'bsp2':bsp()}):
            self.assertEqual(Models(MemoryResources()).bounds('vehicles/test/hull.model')['bounds'],[[0,0,0],[2,3,4]])
        with patch('bake_vehicle_geometry_0922._sections',return_value={}):
            with self.assertRaises(KeyError):Models(MemoryResources()).bounds('vehicles/test/hull.model')
        identity[-1]=1.
        payloads['vehicles/test/hull.visual_processed']=write_packed_xml(element(node=element(transform=PackedValue(TYPE_VECTOR,struct.pack('<12f',*identity)))))
        with self.assertRaises(ValueError):Models(MemoryResources()).bounds('vehicles/test/hull.model')
        identity[-1]=0.
        payloads['vehicles/test/hull.visual_processed']=write_packed_xml(element(
            node=element(transform=PackedValue(TYPE_VECTOR,struct.pack('<12f',*identity))),primitivesName='vehicles/other'))
        with self.assertRaises(ValueError):Models(MemoryResources()).bounds('vehicles/test/hull.model')

    def test_identical_package_duplicates_are_safe_but_conflicting_ones_are_unavailable(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for name in ['a.pkg','b.pkg']:
                with zipfile.ZipFile(root/name,'w') as archive:archive.writestr('vehicles/test/hull.model',b'same')
            resources=Resources(root)
            try:self.assertEqual(resources.read('vehicles/test//HULL.model'),b'same')
            finally:resources.close()
            with zipfile.ZipFile(root/'b.pkg','w') as archive:archive.writestr('vehicles/test/hull.model',b'different')
            resources=Resources(root)
            try:
                result=available(lambda:resources.read('vehicles/test/hull.model'))
                self.assertEqual(result['status'],'unavailable')
                self.assertIn('ambiguous',result['reason'])
            finally:resources.close()

    def test_placeholder_and_missing_resources_never_become_geometry(self):
        self.assertEqual(normalize('vehicles/test//HULL.model'),'vehicles/test/hull.model')
        with self.assertRaises(ValueError):normalize('vehicles/../outside.model')
        with self.assertRaises(ValueError):Models(None).bounds('vehicles/russian/R00_Placeholder/hull.model')
        result=available(lambda:(_ for _ in ()).throw(KeyError('missing BSP')))
        self.assertEqual(result['status'],'unavailable')


if __name__=='__main__':unittest.main()
