"""Prueba local en Linux. Todos los certificados son efímeros."""
from pathlib import Path
import subprocess
import tempfile

import pymupdf as pdf

binary = Path("target/debug/edufirma").resolve()


def command(*args, ok=True):
    result = subprocess.run(args, input=b"demo\n", capture_output=True)
    assert (result.returncode == 0) == ok, result.stderr.decode()
    return result.stdout.decode().strip()


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    for i in range(1, 4):
        command("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                "-keyout", root/"key", "-out", root/"cert", "-subj", f"/CN=Demo {i}")
        command("openssl", "pkcs12", "-export", "-inkey", root/"key",
                "-in", root/"cert", "-out", root/f"{i}.p12", "-passout", "pass:demo")

    for streams in (0, 1):
        doc = pdf.open()
        page = doc.new_page()
        page.insert_text((70, 70), "EduFirma")
        source = root/f"demo{streams}.pdf"
        doc.save(source, use_objstms=streams)
        protected = root/f"docmdp{streams}.pdf"
        doc.xref_set_key(doc.pdf_catalog(), "Perms", "<</DocMDP 1 0 R>>")
        doc.save(protected)
        command(binary, protected, root/"1.p12", "1", "40", "100", ok=False)
        for i in range(1, 4):
            original = source.read_bytes()
            target = Path(command(binary, source, root/f"{i}.p12", "1", "40", str(i*100)))
            assert target.read_bytes().startswith(original) and source.read_bytes() == original
            report = command("pdfsig", target)
            assert report.count("Signature is Valid.") == i, report
            assert all(f"CN=Demo {n}" in report for n in range(1, i+1))
            with pdf.open(target) as signed:
                assert len(list(signed[0].widgets())) == i
            source = target
        command(binary, source, root/"1.p12", "1", "40", "100", ok=False)
        tampered = root/"alterado.pdf"
        tampered.write_bytes(source.read_bytes().replace(b"%PDF-1.", b"%PDF-2.", 1))
        command(binary, tampered, root/"1.p12", "1", "40", "400", ok=False)
        assert not (root/"alterado_EduFirma.pdf").exists()
        print(f"OK con use_objstms={streams}")
