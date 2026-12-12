import io
import struct
import sys
import unittest
import zlib
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from bake_environment_0922 import decode_heights, decode_holes, water_cells


class EnvironmentExportTest(unittest.TestCase):
    def test_height_png_keeps_signed_32_bit_millimetres(self):
        values = [-123456, 987654] + [0]*47
        image = Image.frombytes('RGBA', (7,7), struct.pack('<49i', *values))
        png = io.BytesIO()
        image.save(png, format='PNG')
        header = struct.pack('<4s8I', b'hmp\0',7,7,0,4,0,0,0,0)
        result = decode_heights(header + png.getvalue())
        self.assertEqual(result['heights_mm'],values)
        self.assertEqual((result['width'],result['height']),(7,7))
        with self.assertRaises(ValueError):
            decode_heights(header[:4]+struct.pack('<I',9)+header[8:]+png.getvalue())

    def test_holes_are_preserved_without_assuming_bit_order(self):
        mask = bytes([1,128,0,255,16,32,64,2])
        raw = struct.pack('<4s3I', b'hol\0',8,8,1)+mask
        wrapped = b'\0piz\x21\x90\xaf\x42'+struct.pack('<I',len(raw))+zlib.compress(raw)
        decoded = decode_holes(wrapped)
        self.assertEqual(decoded,{'width':8,'height':8,'bytes':list(mask)})
        for bad in [wrapped[:-1],wrapped+b'extra',wrapped[:8]+struct.pack('<I',1)+wrapped[12:]]:
            with self.assertRaises(ValueError):
                decode_holes(bad)

    def test_water_records_keep_local_bounds_transform_and_source_identity(self):
        record = {'position':(10,20,30),'orientation':0.7,'start_id':1,'end_id':2}
        cells = [(0,0,0,1,1,1),(-2,0,-3,2,0.1,3)]
        result = water_cells([record],cells)
        self.assertEqual(result[0]['bounds'],[(-2.,0.,-3.),(2.,0.1,3.)])
        self.assertEqual(result[0]['cell_id'],1)
        self.assertEqual(result[0]['position'],(10.,20.,30.))
        self.assertEqual(result[0]['orientation'],0.7)
        record['end_id']=3
        with self.assertRaises(ValueError): water_cells([record],cells)
        record['end_id']=2
        cells[1]=(-2,0,-3,-2,0.1,3)
        with self.assertRaises(ValueError): water_cells([record],cells)


if __name__ == '__main__':
    unittest.main()
