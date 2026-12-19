#!/usr/bin/env python3
"""Execute isolated #1513 terrain kernels in a bounded x86 emulator.

Never launches WorldOfTanks.exe. Only audited point-height/point-hole functions
and their small getters may execute. The PE image is read/execute-only; scratch
objects and stack live in private emulated memory. This is a kernel contract
audit, not acceptance of native Windows terrain collision or vehicle physics.
"""
import argparse
import json
import math
from pathlib import Path
import struct

from bake_navigation_0922 import bwwa_contains
from inspect_client import inspect_client


HEIGHT = 0x00ad4d80
HOLE = 0x00ae09c0
EXIT = 0x60000000
HEAP = 0x40000000
STACK = 0x5000ff00
FORMAT = 'wot-native-terrain-reference-v1'


class NativeTerrain:
    def __init__(self, executable):
        import pefile
        import unicorn
        from unicorn import x86_const
        self.uc_api = unicorn
        self.reg = x86_const
        pe = pefile.PE(str(executable))
        base = pe.OPTIONAL_HEADER.ImageBase
        if pe.FILE_HEADER.Machine != 0x14c or base != 0x400000:
            raise ValueError('unsupported terrain-kernel image')
        read = lambda address, size: pe.get_data(address-base, size)
        word = lambda address: struct.unpack('<I', read(address,4))[0]
        for table, slot, method, name in (
                (0x150d2ac,20,HEIGHT,b'.?AVTerrainHeightMap2@Terrain@BW@@\0'),
                (0x150d9c0,11,HOLE,b'.?AVTerrainHoleMap2@Terrain@BW@@\0')):
            locator = word(table-4)
            descriptor = word(locator+12)
            if word(table+slot*4) != method or read(descriptor+8,len(name)) != name:
                raise ValueError('terrain RTTI/vtable contract mismatch')
        # Review anchors: checkerboard parity, packed-bit address/LSB mask,
        # point coordinate scaling, PNG int32->float32 multiply and its scale.
        anchors = {
            0xad4e67: '8bc133c2a8010f8415010000',
            0xae0994: '8b77108bc10faff283e1078b5708c1f8035f03f0b801000000d3e08404165e0f95c05dc2',
            0xae0a16: 'f30f1045fcf30f59450cf30f59c8f30f2cc1',
            0xae8c04: '0f100283c7100f5bc00f59c10f1106',
            0xae8c52: '660f6e028d52040f5bc047f30f59c2f30f114416fc',
            0x14b24fc: '6f12833a',
            0x150de90: '6f12833a6f12833a6f12833a6f12833a',
        }
        for address, expected in anchors.items():
            if read(address,len(bytes.fromhex(expected))) != bytes.fromhex(expected):
                raise ValueError('native terrain review anchor changed at %x' % address)
        image_size = (pe.OPTIONAL_HEADER.SizeOfImage+4095)&~4095
        self.uc = unicorn.Uc(unicorn.UC_ARCH_X86,unicorn.UC_MODE_32)
        self.uc.mem_map(base,image_size)
        self.uc.mem_write(base,pe.get_memory_mapped_image())
        self.uc.mem_protect(base,image_size,unicorn.UC_PROT_READ|unicorn.UC_PROT_EXEC)
        self.uc.mem_map(HEAP,16*1024*1024,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        self.uc.mem_map(0x50000000,0x10000,unicorn.UC_PROT_READ|unicorn.UC_PROT_WRITE)
        self.uc.mem_map(EXIT,0x1000,unicorn.UC_PROT_READ|unicorn.UC_PROT_EXEC)
        self.uc.reg_write(x86_const.UC_X86_REG_MXCSR,0x1f80)
        allowed = ((HEIGHT,0xad50ae),(HOLE,0xae0a68),(0xae0960,0xae09ba),
                   (0xae1250,0xae12e1),(0xad2d10,0xad2d14),(0x13f5f80,0x13f5f84))
        def boundary(uc,address,size,unused):
            if not any(start <= address and address+size <= end for start,end in allowed):
                raise ValueError('native kernel escaped audited code: %x' % address)
        self.uc.hook_add(unicorn.UC_HOOK_BLOCK,boundary)
        self.selected = None
        self.height_calls = 0
        self.hole_calls = 0

    def word(self,address,value):
        self.uc.mem_write(address,struct.pack('<I',value))

    def scalar(self,address,value):
        self.uc.mem_write(address,struct.pack('<f',value))

    def select(self,chunk):
        if self.selected is chunk:
            return
        self.selected = chunk
        width,height = chunk['width'],chunk['height']
        if not 6 <= width <= 1029 or not 6 <= height <= 1029:
            raise ValueError('invalid native height image dimensions')
        rows, pixels = HEAP+0x1000,HEAP+0x10000
        # The producer uses CVTDQ2PS then MULPS by 0.001f32. Round both operations.
        f32 = lambda value: struct.unpack('<f',struct.pack('<f',value))[0]
        factor = f32(0.001)
        values = [f32(f32(value)*factor) for value in chunk['heights_mm']]
        if len(values) != width*height:
            raise ValueError('invalid native height image sample count')
        self.uc.mem_write(pixels,struct.pack('<%df' % len(values),*values))
        for z in range(height):
            self.word(rows+z*4,pixels+z*width*4)
        self.word(HEAP+0x1c,rows)
        self.word(HEAP+0x20,width)
        self.word(HEAP+0x24,height)
        self.word(HEAP+0x4c,2)
        self.scalar(HEAP+0x5c,100/(width-5))
        self.scalar(HEAP+0x60,100/(height-5))
        mask = chunk['holes']
        obj = HEAP+0x800000
        self.uc.mem_write(obj,bytes(0x80))
        self.word(obj,0x150d9c0)
        self.scalar(obj+8,100)
        if mask:
            stride = (mask['width']+7)//8
            if not 0 < mask['width'] <= 4096 or not 0 < mask['height'] <= 4096 or len(mask['bytes']) != stride*mask['height']:
                raise ValueError('invalid native hole image')
            self.word(obj+0x18,obj+0x1000)
            self.word(obj+0x1c,mask['width'])
            self.word(obj+0x20,stride)
            self.word(obj+0x24,mask['height'])
            self.word(obj+0x34,mask['width'])
            self.word(obj+0x38,mask['height'])
            self.uc.mem_write(obj+0x1000,bytes(mask['bytes']))
        else:
            self.uc.mem_write(obj+0x42,b'\x01')

    def call(self,function,obj,x,z):
        # A real caller consumes the x87 scalar return. Reset its empty state between
        # isolated calls rather than letting FLD results accumulate in the emulator.
        self.uc.reg_write(self.reg.UC_X86_REG_FPSW,0)
        self.uc.reg_write(self.reg.UC_X86_REG_FPTAG,0xffff)
        self.uc.mem_write(STACK,struct.pack('<Iff',EXIT,x,z))
        self.uc.reg_write(self.reg.UC_X86_REG_ESP,STACK)
        self.uc.reg_write(self.reg.UC_X86_REG_ECX,obj)
        self.uc.emu_start(function,EXIT,count=5000)
        if self.uc.reg_read(self.reg.UC_X86_REG_EIP) != EXIT:
            raise ValueError('native terrain kernel exceeded its instruction budget')

    def hole(self,x,z):
        self.call(HOLE,HEAP+0x800000,x,z)
        self.hole_calls += 1
        return bool(self.uc.reg_read(self.reg.UC_X86_REG_EAX)&0xff)

    def height(self,x,z):
        self.call(HEIGHT,HEAP,x,z)
        self.height_calls += 1
        # The function writes its scalar result to its first stack argument before FLD/RET.
        return struct.unpack('<f',self.uc.mem_read(STACK+4,4))[0]


def reference_cases(kernel,asset):
    chunks = {tuple(c['coordinate']): c for c in asset['chunks']}
    def query(x,z):
        coordinate = math.floor(x/100),math.floor(z/100)
        chunk = chunks.get(coordinate)
        value,status = None,'missing_terrain'
        if chunk:
            kernel.select(chunk)
            local_x,local_z = x-coordinate[0]*100,z-coordinate[1]*100
            if kernel.hole(local_x,local_z):
                status = 'terrain_hole'
            else:
                status,value = 'terrain_surface',kernel.height(local_x,local_z)
        surface = None
        for cell in asset['water_cells']:
            bounds = tuple(cell['bounds'][0])+tuple(cell['bounds'][1])
            if bwwa_contains(cell,bounds,x,z):
                surface = cell['position'][1] if surface is None else max(surface,cell['position'][1])
        depth = None if value is None else (0 if surface is None else max(0,surface-value))
        bits = None if value is None else struct.unpack('<I',struct.pack('<f',value))[0]
        return {'map':asset['identity']['map'],'x':x,'z':z,'height':value,'height_bits':bits,'status':status,
                'water_surface':surface,'water_depth':depth}
    for chunk in asset['chunks']:
        sx,sz = 100/(chunk['width']-5),100/(chunk['height']-5)
        points = [(0,0),(.25*sx,.25*sz),(.75*sx,.25*sz),(.25*sx,.75*sz),(.75*sx,.75*sz),
                  (1.25*sx,.25*sz),(1.75*sx,.75*sz),(31.25,68.75),(99.999,.001)]
        mask = chunk['holes']
        if mask:
            stride = (mask['width']+7)//8
            # Every bit position in a nonzero byte, plus another row to expose row/column reversal.
            first = next((i for i,v in enumerate(mask['bytes']) if v),0)
            row,byte = divmod(first,stride)
            for bit in range(8):
                for sample_row in (row,(row+1)%mask['height']):
                    points.append(((byte*8+bit+.5)*100/mask['width'],(sample_row+.5)*100/mask['height']))
        for x,z in points:
            yield query(chunk['coordinate'][0]*100+x,chunk['coordinate'][1]*100+z)
    for cell in asset['water_cells']:
        x = (cell['bounds'][0][0]+cell['bounds'][1][0])/2
        z = (cell['bounds'][0][2]+cell['bounds'][1][2])/2
        cosine,sine = math.cos(cell['orientation']),math.sin(cell['orientation'])
        yield query(cell['position'][0]+x*cosine-z*sine,cell['position'][2]+x*sine+z*cosine)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client',required=True)
    parser.add_argument('--environments',required=True)
    parser.add_argument('--output',required=True)
    args = parser.parse_args()
    inspect_client(Path(args.client))
    kernel = NativeTerrain(Path(args.client)/'WorldOfTanks.exe')
    root = Path(args.environments)
    audit = json.loads((root/'audit.json').read_text(encoding='utf-8'))
    cases = []
    for entry in audit['maps']:
        asset = json.loads((root/(entry['map']+'.json')).read_text(encoding='utf-8'))
        if asset['identity'] != {'client_build':'wot-0.9.22.0.1-cn-1513','map':entry['map']}:
            raise ValueError('environment identity mismatch')
        samples = list(reference_cases(kernel,asset))
        cases.extend(samples)
        print(json.dumps({'map':entry['map'],'native_query_cases':len(samples)}),flush=True)
    result = {'format':FORMAT,'authority':'isolated-x86-client-kernels',
              'height_function':'0x00ad4d80','hole_function':'0x00ae09c0','packed_bit_function':'0x00ae0960',
              'pixel_conversion':'int32_to_float32_mul_0.001f32',
              'height_calls':kernel.height_calls,'hole_calls':kernel.hole_calls,'cases':cases}
    Path(args.output).write_text(json.dumps(result,separators=(',',':'),allow_nan=False)+'\n',encoding='utf-8')
    print(json.dumps({'maps':len(audit['maps']),'cases':len(cases),'height_calls':kernel.height_calls,'hole_calls':kernel.hole_calls}),flush=True)


if __name__ == '__main__':
    main()
