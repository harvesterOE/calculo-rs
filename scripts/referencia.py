"""Cria vetores de controle com métodos isolados da distribuição 2.16.0."""
import hashlib
import os
import pathlib
import random
import subprocess
import sys
import tempfile
import zipfile

root = pathlib.Path(__file__).resolve().parents[1]
source = pathlib.Path(sys.argv[1])
digest = "f3526317b018c786f307adb2dba043cd35350a7e74ae85511b637b08be1f613e"
with source.open("rb") as f:
    if hashlib.file_digest(f, "sha256").hexdigest() != digest:
        raise SystemExit("Instalador diferente do verificado. Esperado o x64 2.16.0 do TRT8.")
rng = random.Random(2160)
rows = [
    "2200 220 1.5 10 false 10 true true 1.02 2000 8 100 3",
    "1 8 1 1 false 0 false true 1 0 8 0 0",
    "3 8 1 1 false 0 false true 1 0 2 0 0",
    "2000 30 1 3 true 500 false true 1.012345 100 8 50 2.5",
    "2000 30 1 3 true 500 true true 1.012345 100 8 50 2.5",
    "3076.55 220 1.5 32.7 false 0 false false 1 100 2 0 1",
]
def val(bound, scale):
    return f"{rng.randrange(1, bound) / 10**scale:.{scale}f}"

for i in range(250):
    rows.append(" ".join([val(9999999, 2), str(rng.choice([3, 7, 12, 26, 30, 180, 200, 220])),
        val(3000, 3), val(99999, 3), str(i % 7 == 1).lower(), val(120000, 2),
        str(i % 2 == 1).lower(), str(i % 13 != 0).lower(), val(3000000, 6),
        val(999999, 2), rng.choice(["2", "8"]), val(30000, 2), val(4000, 2)]))

with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(source) as package:
    for name in package.namelist():
        if "/WEB-INF/lib/" in name and name.endswith(".jar"):
            (pathlib.Path(tmp) / pathlib.Path(name).name).write_bytes(package.read(name))
    cp = str(pathlib.Path(tmp) / "*")
    classes = ["Referencia", "Encargos", "Amostra", "VetoresPeriodos", "Indices"]
    subprocess.run(["javac", "-proc:none", "-encoding", "UTF-8", "-cp", cp, "-d", tmp,
                    *[str(root / "scripts" / (c + ".java")) for c in classes]], check=True)
    java = ["java", "-Duser.timezone=UTC", "-cp", tmp + os.pathsep + cp]
    output = subprocess.run([*java, "Referencia"],
                            input="\n".join(rows) + "\n", text=True, capture_output=True, check=True)
    lines = output.stdout.strip().splitlines()
    assert len(lines) == len(rows) and all(len(line.split()) == 6 for line in lines)
    expected = "".join(f"{q} | {a}\n" for q, a in zip(rows, lines))
    if expected != (root / "tests/referencia.txt").read_text(encoding="ascii"):
        raise SystemExit("Divergência nos vetores de verbas.")
    for nome, arquivo in (("Encargos", "encargos"), ("VetoresPeriodos", "periodos"), ("Indices", "indices")):
        out = subprocess.check_output([*java, nome], text=True)
        if out.splitlines() != (root / f"tests/{arquivo}.txt").read_text(encoding="ascii").splitlines():
            raise SystemExit(f"Divergência nos vetores de {nome}.")
    amostra = pathlib.Path(tmp) / "amostra.pjc"
    subprocess.run([*java, "Amostra", str(amostra)], check=True, stdout=subprocess.DEVNULL)
    if amostra.read_bytes() != (root / "exemplos/amostra.pjc").read_bytes():
        raise SystemExit("Divergência na amostra XML.")
    print("Referências conferidas: verbas, FGTS, juros, encargos (mensal + RRA), períodos, índices e XML.")
