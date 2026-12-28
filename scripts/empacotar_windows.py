"""Empacota o calculo-rs para Windows x64:
1. Compila `calculo-rs.exe` (CLI + MCP) e `calculo-rs-app.exe` (App Desktop GUI) em release.
2. Gera `target/payload-instalador.zip` com os binários, ícone, documentação e exemplos.
3. Compila `calculo-rs-instalador.exe` com o payload embutido e grava em `dist/`.
4. Gera também a distribuição portátil `dist/calculo-rs-<versao>-windows-x64-portatil.zip`
   e o arquivo `dist/SHA256SUMS.txt`.
"""

from pathlib import Path
import hashlib
import re
import shutil
import subprocess
import sys
import zipfile


ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
TARGET = ROOT / "target"
RELEASE = TARGET / "release"


def versao_cargo() -> str:
    txt = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', txt, re.M)
    if not m:
        raise RuntimeError("Versão não encontrada em Cargo.toml")
    return m.group(1)


def rodar(cmd: list[str]) -> None:
    print(">>", " ".join(cmd))
    subprocess.run(cmd, cwd=ROOT, check=True)


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for bloco in iter(lambda: f.read(1 << 20), b""):
            h.update(bloco)
    return h.hexdigest()


def montar_zip(destino: Path, arquivos: list[tuple[Path, str]]) -> None:
    destino.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(destino, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for origem, nome_no_zip in arquivos:
            if not origem.is_file():
                raise FileNotFoundError(f"Arquivo esperado ausente: {origem}")
            z.write(origem, arcname=nome_no_zip)


def main() -> None:
    versao = versao_cargo()
    DIST.mkdir(parents=True, exist_ok=True)

    # 1. Compilar CLI/MCP (leve, sem crates GUI) e App Desktop 100% nativo em Rust (feature gui)
    rodar(["cargo", "build", "--release", "--locked", "--bin", "calculo-rs"])
    rodar(["cargo", "build", "--release", "--locked", "--bin", "calculo-rs-app", "--features", "gui"])

    arquivos_pacote = [
        (RELEASE / "calculo-rs.exe", "calculo-rs.exe"),
        (RELEASE / "calculo-rs-app.exe", "calculo-rs-app.exe"),
        (ROOT / "assets" / "calculo-rs.ico", "calculo-rs.ico"),
        (ROOT / "README.md", "README.md"),
        (ROOT / "docs" / "design-ui.md", "docs/design-ui.md"),
        (ROOT / "docs" / "jurisprudencia.md", "docs/jurisprudencia.md"),
        (ROOT / "docs" / "pjc.md", "docs/pjc.md"),
        (ROOT / "exemplos" / "amostra.pjc", "exemplos/amostra.pjc"),
        (ROOT / "exemplos" / "exportar_pjc.json", "exemplos/exportar_pjc.json"),
        (ROOT / "exemplos" / "calcular.json", "exemplos/calcular.json"),
        (ROOT / "exemplos" / "lote.json", "exemplos/lote.json"),
    ]

    # 2. Gerar payload comprimido para o instalador nativo
    payload_zip = TARGET / "payload-instalador.zip"
    montar_zip(payload_zip, arquivos_pacote)

    # 3. Compilar o instalador autocontido embutindo o payload
    rodar([
        "cargo", "build", "--release", "--locked",
        "--bin", "calculo-rs-instalador",
        "--features", "instalador-embutido",
    ])

    instalador_dist = DIST / f"calculo-rs-Instalador-{versao}-x64.exe"
    shutil.copy2(RELEASE / "calculo-rs-instalador.exe", instalador_dist)

    # 4. Gerar pacote portátil (.zip) + binários avulsos em dist/
    portatil_zip = DIST / f"calculo-rs-{versao}-windows-x64-portatil.zip"
    montar_zip(portatil_zip, [(orig, f"calculo-rs-{versao}/{rel}") for orig, rel in arquivos_pacote])

    # 5. Gravar SHA256SUMS.txt
    entregas = [instalador_dist, portatil_zip]
    linhas = [f"{sha256(p)}  {p.name}" for p in entregas]
    (DIST / "SHA256SUMS.txt").write_text("\n".join(linhas) + "\n", encoding="utf-8")

    print("\nPacotes gerados em dist/:")
    for p in entregas:
        print(f"  {p.name} ({p.stat().st_size:,} bytes) SHA-256: {sha256(p)[:16]}...")


if __name__ == "__main__":
    main()
