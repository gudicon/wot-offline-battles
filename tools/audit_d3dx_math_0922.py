#!/usr/bin/env python3
"""Capture the explicitly selected x86 system-D3DX profile in an owned helper.

No game process or client DLL is loaded. Results cover this installed math DLL
and CPU profile, not the stock game's loader or Windows gameplay acceptance.
"""
import argparse
import json
from pathlib import Path
import random
import struct
import subprocess
import queue
import threading
import os


def bits(value):return struct.unpack('<I',struct.pack('<f',value))[0]
def floats(values):return [struct.unpack('<f',struct.pack('<I',v))[0] for v in values]


class Oracle:
    def __init__(self,helper):
        import pefile
        dll=Path(os.environ['SystemRoot'])/'SysWOW64'/'d3dx9_43.dll'
        pe=pefile.PE(str(dll))
        version=pe.VS_FIXEDFILEINFO[0]
        self.version=[version.FileVersionMS>>16,version.FileVersionMS&65535,
            version.FileVersionLS>>16,version.FileVersionLS&65535]
        if pe.FILE_HEADER.Machine!=0x14c or self.version!=[9,29,952,3111]:
            raise ValueError('unreviewed system D3DX image/version')
        for address,value in [(0x18070,bytes.fromhex('00008028')),
            (0x1bca6d,bytes.fromhex('f30f52f0')),(0x3331a,bytes.fromhex('d9fb'))]:
            if pe.get_data(address,len(value))!=value:raise ValueError('D3DX arithmetic anchor mismatch')
        self.helper = str(Path(helper).resolve())
        self.flags = getattr(subprocess,'CREATE_NO_WINDOW',0)
        output = subprocess.run([self.helper,'--info'],text=True,capture_output=True,
            check=True,timeout=30,creationflags=self.flags)
        lines = output.stdout.splitlines()
        expected = ['fpcw 639','mxcsr_control 8064','D3DXVec3TransformNormal 305a7 1baf1a',
            'D3DXVec3Normalize 301d9 1bca21','D3DXQuaternionRotationAxis 332cb 332d6',
            'D3DXMatrixRotationQuaternion 31d8b 31d96']
        if lines != expected:raise ValueError('unreviewed D3DX dispatch/FPU profile: '+repr(lines))
        self.profile = lines

    def batch(self,requests):
        data = ''.join('%d %s\n'%(op,' '.join(str(bits(v)) for v in values)) for op,values in requests)
        output = subprocess.run([self.helper],input=data,text=True,capture_output=True,
            check=True,timeout=30,creationflags=self.flags)
        rows = [[int(value) for value in line.split()] for line in output.stdout.splitlines()]
        if len(rows)!=len(requests):raise ValueError('incomplete D3DX output')
        for (op,_),row in zip(requests,rows):
            if len(row)!=[3,3,4,16,4,16,1,1,1][op] or any(v<0 or v>0xffffffff for v in row):raise ValueError('invalid math output')
        return rows

    def __enter__(self):
        self.process=subprocess.Popen([self.helper],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,text=True,bufsize=1,creationflags=self.flags)
        self.lines=queue.Queue()
        def reader():
            for line in self.process.stdout:self.lines.put(line)
            self.lines.put(None)
        self.reader=threading.Thread(target=reader,daemon=True)
        self.reader.start()
        return self

    def call(self,op,values):
        self.process.stdin.write('%d %s\n'%(op,' '.join(str(bits(v)) for v in values)))
        self.process.stdin.flush()
        line=self.lines.get(timeout=10)
        if line is None:raise ValueError('D3DX helper exited before replying')
        result=[int(value) for value in line.split()]
        if len(result)!=[3,3,4,16,4,16,1,1,1][op]:raise ValueError('invalid math streamed result')
        return result

    def __exit__(self,kind,value,trace):
        self.process.stdin.close()
        try:self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.reader.join(timeout=1)
        error=self.process.stderr.read()
        self.process.stdout.close();self.process.stderr.close()
        if kind is None and self.process.returncode:raise ValueError('D3DX helper failed: '+error)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--helper',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    oracle=Oracle(args.helper)
    rng=random.Random(1513)
    transforms=[];normalizations=[];quaternions=[];matrices=[]
    requests=[]
    for _ in range(512):
        vector=[rng.uniform(-10,10) for _ in range(3)]
        matrix=[rng.uniform(-2,2) for _ in range(16)]
        transforms.append(dict(vector=vector,matrix=matrix));requests.append((0,vector+matrix))
        normalizations.append(dict(vector=vector));requests.append((1,vector))
        angle=rng.uniform(-10,10)
        quaternions.append(dict(axis=vector,angle=angle));requests.append((2,vector+[angle]))
        quaternion=[rng.uniform(-1,1) for _ in range(4)]
        matrices.append(dict(quaternion=quaternion));requests.append((3,quaternion))
    outputs=oracle.batch(requests)
    for i in range(512):
        for j,rows in enumerate([transforms,normalizations,quaternions,matrices]):rows[i]['result_bits']=outputs[i*4+j]
    for vector in [[0.,0.,0.],[1e-10,0.,0.],[1.,0.,0.]]:
        normalizations.append(dict(vector=vector,result_bits=oracle.batch([(1,vector)])[0]))
    # Inertia setup: D3DXMatrixScaling followed by D3DXMatrixInverse.
    scales=[[.02]*3,[3.]*3,[.3,7.,11.],[-2.,5.,.5],[1.,1.,1.]]
    scales+=[[rng.uniform(1e-3,50)]*3 for _ in range(256)]
    scales+=[[rng.uniform(1e-3,5000) for _ in range(3)] for _ in range(256)]
    scales+=[[rng.uniform(-100,100) for _ in range(3)] for _ in range(64)]
    scales=[floats([bits(v) for v in scale]) for scale in scales]
    inverses=[dict(scale=scale,result_bits=row) for scale,row in
        zip(scales,oracle.batch([(5,scale) for scale in scales]))]
    args.output.write_text(json.dumps(dict(format='wot-d3dx-profile-reference-v1',profile=oracle.profile,library_version=oracle.version,
        transforms=transforms,normalizations=normalizations,quaternions=quaternions,matrices=matrices,
        scaling_inverses=inverses),allow_nan=False),encoding='utf-8')
    print('Captured 512 transforms, 515 normalizations, 512 axis quaternions, 512 matrices and %d scaling inverses'%len(inverses))


if __name__=='__main__':main()
