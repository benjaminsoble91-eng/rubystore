"""Zips Payload into an .ipa, same bytes for the same input."""
import os, sys, zipfile
src, out = sys.argv[1:3]
with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for d, ds, fs in os.walk(src):
        ds.sort()
        for f in sorted(fs): p = os.path.join(d, f); i = zipfile.ZipInfo(p, (2026, 12, 30, 12, 0, 0)); i.external_attr = (0o100000 | (os.stat(p).st_mode & 0o777)) << 16; i.compress_type = zipfile.ZIP_DEFLATED; z.writestr(i, open(p, 'rb').read())
