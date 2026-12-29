"""Writes a tiny docx and a tiny pdf into the folder given as argument (the png is copied by the workflow)."""
import sys, zipfile, os

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
w = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
with zipfile.ZipFile(os.path.join(out, "r.docx"), "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("_rels/.rels", '<Relationships xmlns="r"><Relationship Id="1" Type="x/officeDocument" Target="word/document.xml"/></Relationships>')
    z.writestr("word/document.xml", f"<w:document {w}><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body></w:document>")
    z.writestr("docProps/core.xml", '<c xmlns:dcterms="t"><dcterms:modified>2026-01-01</dcterms:modified></c>')

objs = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [4 0 R] /Count 1 >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 5 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
]
s = "BT /F1 12 Tf 20 100 Td (Hello) Tj ET"
objs.append(f"<< /Length {len(s)} >>\nstream\n{s}\nendstream")
b = b"%PDF-1.4\n"
offs = []
for i, o in enumerate(objs, 1):
    offs.append(len(b))
    b += f"{i} 0 obj\n{o}\nendobj\n".encode()
x = len(b)
b += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
b += b"".join(f"{o:010} 00000 n \n".encode() for o in offs)
b += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n".encode()
open(os.path.join(out, "r.pdf"), "wb").write(b)
