"""Regenerate the original Vagus robot and static panel fixtures (stdlib only)."""
import json
import math
from pathlib import Path
import struct
import zlib

ROOT = Path(__file__).resolve().parent


def png():
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))

    # Four deliberately distinct texels, with red at the glTF UV origin.
    scanlines = bytes([0, 240, 60, 40, 255, 40, 180, 240, 255,
                      0, 250, 200, 40, 255, 45, 225, 100, 255])
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>2I5B', 2, 2, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(scanlines)) + chunk(b'IEND', b''))


class Asset:
    def __init__(self):
        self.data = bytearray()
        self.doc = dict(asset=dict(version='2.0', generator='Vagus fixture'),
                        scene=0, bufferViews=[], accessors=[])

    def view(self, data, target=None):
        self.data.extend(b'\0' * (-len(self.data) % 4))
        view = dict(buffer=0, byteOffset=len(self.data), byteLength=len(data))
        if target is not None:
            view['target'] = target
        self.data.extend(data)
        self.doc['bufferViews'].append(view)
        return len(self.doc['bufferViews']) - 1

    def accessor(self, rows, kind, component=5126, target=None, bounds=False, normalized=False):
        fmt = {5121: 'B', 5123: 'H', 5126: 'f'}[component]
        values = struct.pack('<' + fmt * sum(map(len, rows)), *(v for row in rows for v in row))
        acc = dict(bufferView=self.view(values, target), componentType=component, count=len(rows), type=kind)
        if bounds:
            acc.update(min=list(map(min, zip(*rows))), max=list(map(max, zip(*rows))))
        if normalized:
            acc['normalized'] = True
        self.doc['accessors'].append(acc)
        return len(self.doc['accessors']) - 1

    def materials(self, image):
        self.doc.update(images=[image],
                        samplers=[dict(magFilter=9728, minFilter=9728, wrapS=33071, wrapT=10497)],
                        textures=[dict(source=0, sampler=0)],
                        materials=[dict(name='Paint', doubleSided=True, pbrMetallicRoughness=dict(
                            baseColorFactor=[0.8, 0.7, 0.5, 0.75], baseColorTexture=dict(index=0, texCoord=1),
                            metallicFactor=0.2, roughnessFactor=0.65), alphaMode='MASK', alphaCutoff=0.4),
                            dict(name='Visor', doubleSided=True, pbrMetallicRoughness=dict(
                                baseColorFactor=[0.15, 0.85, 0.95, 1], metallicFactor=0))])

    def mesh(self, positions, uvs, indices, material=0, joints=None, mode=4):
        attributes = dict(POSITION=self.accessor(positions, 'VEC3', target=34962, bounds=True),
                          TEXCOORD_0=self.accessor([(0, 0)] * len(uvs), 'VEC2', 5123, 34962, normalized=True),
                          TEXCOORD_1=self.accessor(uvs, 'VEC2', 5123, 34962, normalized=True))
        if joints is not None:
            attributes.update(JOINTS_0=self.accessor([(j, 0, 0, 0) for j, _ in joints], 'VEC4', 5121, 34962),
                              WEIGHTS_0=self.accessor([(w, 255-w, 0, 0) for _, w in joints], 'VEC4', 5121, 34962,
                                                      normalized=True))
        return dict(attributes=attributes,
                    indices=self.accessor([(i,) for i in indices], 'SCALAR', 5123, 34963),
                    material=material, mode=mode)

    def gltf(self, stem):
        self.doc['buffers'] = [dict(byteLength=len(self.data), uri=f'{stem}.bin')]
        (ROOT / f'{stem}.gltf').write_text(json.dumps(self.doc, indent=2) + '\n')
        (ROOT / f'{stem}.bin').write_bytes(self.data)

    def glb(self, stem):
        self.doc['buffers'] = [dict(byteLength=len(self.data))]
        encoded = json.dumps(self.doc, separators=(',', ':')).encode()
        encoded += b' ' * (-len(encoded) % 4)
        binary = self.data + b'\0' * (-len(self.data) % 4)
        (ROOT / f'{stem}.glb').write_bytes(
            struct.pack('<4sII', b'glTF', 2, 28 + len(encoded) + len(binary))
            + struct.pack('<I4s', len(encoded), b'JSON') + encoded
            + struct.pack('<I4s', len(binary), b'BIN\0') + binary)


QUAD_UVS = [(0, 65535), (65535, 65535), (65535, 0), (0, 0)]
QUAD_INDICES = [0, 1, 2, 0, 2, 3]


def panel():
    asset = Asset()
    asset.materials(dict(uri='paint%20swatches.png'))
    asset.doc.update(scenes=[dict(nodes=[0])],
                     nodes=[dict(children=[1], translation=[2, 3, 0]),
                            dict(mesh=0, scale=[2, 1, 1])],
                     meshes=[dict(primitives=[
                         asset.mesh([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)],
                                    QUAD_UVS, [0, 1, 3, 2], mode=5),
                         asset.mesh([(1, 0, 0), (2, 0, 0), (1, 1, 0)], QUAD_UVS[:3], [0, 1, 2], 1)])])
    asset.gltf('panel')
    (ROOT / 'paint swatches.png').write_bytes(png())


def robot():
    asset = Asset()
    asset.materials(dict(bufferView=asset.view(png()), mimeType='image/png'))
    pivot = (0.4, 0.55, 0)
    positions, uvs, joints, indices = [], [], [], []

    def quad(x0, y0, x1, y1, joint):
        indices.extend(len(positions) + i for i in QUAD_INDICES)
        positions.extend([(x0, y0, 0), (x1, y0, 0), (x1, y1, 0), (x0, y1, 0)])
        uvs.extend(QUAD_UVS)
        joints.extend([(joint, 255)] * 4)

    quad(-0.4, -0.45, 0.4, 0.65, 0)  # torso
    quad(-0.31, 0.69, 0.31, 1.13, 0)  # head
    quad(-0.34, -0.95, -0.06, -0.48, 0)  # left leg
    quad(0.06, -0.95, 0.34, -0.48, 0)  # right leg
    quad(pivot[0], pivot[1] - 0.18, 1.15, pivot[1], 1)  # hinged arm
    joints[16] = (1, 128)  # shoulder seam shares the arm and body joints
    painted = asset.mesh(positions, uvs, indices, joints=joints)
    visor = asset.mesh([(-0.24, 0.85, 0.01), (0.24, 0.85, 0.01),
                        (0.24, 1.02, 0.01), (-0.24, 1.02, 0.01)],
                       QUAD_UVS, QUAD_INDICES, material=1, joints=[(0, 255)] * 4)
    identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
    inverse_arm = identity[:12] + [-v for v in pivot] + [1]
    inverse = asset.accessor([identity, inverse_arm], 'MAT4')
    times = asset.accessor([(0,), (1,), (2,)], 'SCALAR', bounds=True)

    def clip(name, node, path, keys, kind, interpolation):
        return dict(name=name, channels=[dict(sampler=0, target=dict(node=node, path=path))],
                    samplers=[dict(input=times, output=asset.accessor(keys, kind), interpolation=interpolation)])

    rotate = (0, 0, math.sqrt(0.5), math.sqrt(0.5))
    zero = (0, 0, 0)
    asset.doc.update(scenes=[dict(nodes=[0, 1])],
                     nodes=[dict(name='Robot', mesh=0, skin=0),
                            dict(name='Body', children=[2]), dict(name='Arm', translation=pivot)],
                     meshes=[dict(primitives=[painted, visor])],
                     skins=[dict(joints=[1, 2], skeleton=1, inverseBindMatrices=inverse)],
                     animations=[clip('Wave', 2, 'rotation', [(0, 0, 0, 1), rotate, (0, 0, 0, 1)],
                                      'VEC4', 'LINEAR'),
                                 clip('Bob', 1, 'translation', [zero, zero, zero, zero, (0, 0.4, 0), zero,
                                                                zero, zero, zero], 'VEC3', 'CUBICSPLINE'),
                                 clip('Stretch', 1, 'scale', [(1, 1, 1), (1, 1.5, 1), (1, 1, 1)],
                                      'VEC3', 'STEP')])
    asset.glb('robot')


if __name__ == '__main__':
    panel()
    robot()
