"""Writes the PDFs hold-win's tests read, next to itself: `python3 make_pdfs.py`.

trois-pages.pdf   three pages, each with a red rectangle over its top left quarter as it
                  is shown: A4 upright, A4 lying, and 300 x 400 pt turned by /Rotate 90
protege.pdf       one page that needs the user password "secret" to open (standard
                  security handler, revision 3, RC4 128 bits)

Only Python's standard library is used, and the same bytes come out each time.
"""

import hashlib
from pathlib import Path

PAD = bytes.fromhex("28bf4e5e4e758a4164004e56fffa01082e2e00b6d0683e802f0ca9fe6453697a")
FILE_ID = hashlib.md5(b"hold").digest()
PERMISSIONS = -4 & 0xFFFFFFFF


def rc4(key, data):
    s, j = list(range(256)), 0
    for i in range(256):
        j = (j + s[i] + key[i % len(key)]) % 256
        s[i], s[j] = s[j], s[i]
    out, i, j = bytearray(), 0, 0
    for byte in data:
        i = (i + 1) % 256
        j = (j + s[i]) % 256
        s[i], s[j] = s[j], s[i]
        out.append(byte ^ s[(s[i] + s[j]) % 256])
    return bytes(out)


def rc4_20(key, data):
    for n in range(20):
        data = rc4(bytes(b ^ n for b in key), data)
    return data


def md5_51(data):
    for _ in range(51):
        data = hashlib.md5(data).digest()
    return data


def security(user, owner):
    """The file's key and its /Encrypt dictionary (ISO 32000-1, 7.6.3, algorithms 2, 3, 5)."""
    user, owner = (user + PAD)[:32], (owner + PAD)[:32]
    o = rc4_20(md5_51(owner), user)
    key = md5_51(user + o + PERMISSIONS.to_bytes(4, "little") + FILE_ID)
    u = rc4_20(key, hashlib.md5(PAD + FILE_ID).digest()) + bytes(16)
    return key, (
        f"<< /Filter /Standard /V 2 /R 3 /Length 128 /P -4 /O <{o.hex()}> /U <{u.hex()}> >>"
    ).encode()


def pdf(pages, password=None):
    """A PDF of `pages`: (width, height, rotation, rectangle), in points."""
    key, encrypt = security(password, b"owner") if password else (None, None)
    count = len(pages)
    kids = " ".join(f"{3 + 2 * i} 0 R" for i in range(count))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Count {count} /Kids [{kids}] >>".encode(),
    ]
    for i, (width, height, rotation, rectangle) in enumerate(pages):
        number = 4 + 2 * i
        content = f"1 0 0 rg {rectangle} re f\n".encode()
        if key:
            salt = number.to_bytes(3, "little") + bytes(2)
            content = rc4(hashlib.md5(key + salt).digest(), content)
        objects.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] "
            f"/Rotate {rotation} /Resources << >> /Contents {number} 0 R >>".encode()
        )
        objects.append(
            f"<< /Length {len(content)} >>\nstream\n".encode() + content + b"\nendstream"
        )
    if encrypt:
        objects.append(encrypt)
    out, offsets = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n"), []
    for number, body in enumerate(objects, 1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode()
    out += b"".join(f"{offset:010} 00000 n \n".encode() for offset in offsets)
    out += f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R".encode()
    if encrypt:
        out += f" /Encrypt {len(objects)} 0 R /ID [<{FILE_ID.hex()}> <{FILE_ID.hex()}>]".encode()
    return bytes(out + f" >>\nstartxref\n{xref}\n%%EOF\n".encode())


if __name__ == "__main__":
    here = Path(__file__).parent
    three = [
        (595, 842, 0, "0 421 297 421"),
        (842, 595, 0, "0 297 421 298"),
        (300, 400, 90, "0 0 150 200"),
    ]
    (here / "trois-pages.pdf").write_bytes(pdf(three))
    (here / "protege.pdf").write_bytes(pdf(three[:1], password=b"secret"))
