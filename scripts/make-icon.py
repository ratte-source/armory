"""Generate the app's simple grid mark without image dependencies."""
import pathlib, struct, zlib
target = pathlib.Path(__file__).resolve().parents[1] / 'src-tauri' / 'icons'
target.mkdir(exist_ok=True)
size = 256
rows = bytearray()
for y in range(size):
    rows.append(0)
    for x in range(size):
        ink = any(x0 <= x < x0 + 51 and y0 <= y < y0 + 51 for x0 in (63, 142) for y0 in (63, 142))
        rows.extend((233, 239, 224, 255) if ink else (41, 78, 64, 255))
def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB',size,size,8,6,0,0,0)) + chunk(b'IDAT',zlib.compress(rows)) + chunk(b'IEND',b'')
(target/'icon.png').write_bytes(png)
(target/'icon.ico').write_bytes(struct.pack('<HHH',0,1,1) + struct.pack('<BBBBHHII',0,0,0,0,1,32,len(png),22) + png)
