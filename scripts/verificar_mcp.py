"""Ensaio opcional com cliente MCP real e validação dos esquemas. Requer mcp 1.x e jsonschema."""
import asyncio
import json
import pathlib
import subprocess
import sys
import jsonschema
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

root = pathlib.Path(__file__).resolve().parents[1]
binary = str(pathlib.Path(sys.argv[1]).resolve())

async def verificar(permitir_pjc):
    args = ["mcp"]
    if permitir_pjc:
        args.extend(["--dados", str(root / "exemplos")])
    params = StdioServerParameters(command=binary, args=args)
    async with stdio_client(params) as io:
        async with ClientSession(*io) as cliente:
            inicio = await cliente.initialize()
            tools = (await cliente.list_tools()).tools
            nomes = {t.name for t in tools}
            assert ("auditar_pjc" in nomes) == permitir_pjc
            assert ("inspecionar_pjc" in nomes) == permitir_pjc
            print(inicio.serverInfo.name, inicio.protocolVersion, len(tools), "ferramentas")
            for tool in tools:
                exemplo = json.loads(subprocess.check_output([binary, "exemplo", tool.name]))
                jsonschema.Draft202012Validator.check_schema(tool.inputSchema)
                jsonschema.validate(exemplo, tool.inputSchema)
                resp = await cliente.call_tool(tool.name, exemplo)
                assert not resp.isError, resp
                assert resp.structuredContent == json.loads(resp.content[0].text)
                print("OK",tool.name)
            erro = await cliente.call_tool("calcular", {"ocorrencias":[]})
            assert erro.isError
            await cliente.send_ping()

if __name__ == "__main__":
    asyncio.run(verificar(False))
    asyncio.run(verificar(True))
