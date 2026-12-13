# kesto-mcp

Servidor [MCP](https://modelcontextprotocol.io/) de Kesto: un puente HTTP entre un agente y la API de Kesto. Expone un catálogo cerrado de **nueve herramientas** —lectura del estado (repositorios, targets, tareas, snapshots, ejecuciones y salud) y lanzamiento de copias (`run_backup`)—; **ninguna restaura ni borra** nada.

## Instalación

```bash
cargo install kesto-mcp
```

El crate se publica en crates.io en cada release de Kesto, con la misma versión que el paquete raíz.

## Uso por stdio (por defecto)

El transporte por defecto es stdio, pensado para que lo lance el cliente MCP (opencode, Claude Desktop, …). Solo necesita saber dónde está la API:

```json
{
  "mcp": {
    "kesto": {
      "type": "local",
      "command": ["kesto-mcp"],
      "environment": {
        "KESTO_URL": "http://127.0.0.1:8080",
        "KESTO_API_TOKEN": "kesto_..."
      }
    }
  }
}
```

`KESTO_API_TOKEN` es la clave de API creada en **Ajustes > Claves API** del panel de Kesto: con alcance `read` el agente solo consulta; con `run` puede además lanzar copias. Ningún token —ni siquiera uno con `run`— restaura ni borra.

## Transporte HTTP

Con `--transport http` el mismo catálogo se sirve por Streamable HTTP de larga duración:

```bash
kesto-mcp --transport http [--bind 127.0.0.1:8931]
```

La dirección se puede fijar también con `KESTO_MCP_BIND_ADDRESS` (defecto: `127.0.0.1:8931`) y los hosts admitidos con `KESTO_MCP_ALLOWED_HOSTS` (separados por comas). En este modo, la cabecera `Authorization` de cada petición manda sobre `KESTO_API_TOKEN`.

## Documentación

- [docs/FEATURE-030-mcp.md](../docs/FEATURE-030-mcp.md) — diseño del servidor MCP: catálogo, alcances y transportes.
- [docs/ENTORNO.md](../docs/ENTORNO.md) — variables de entorno de Kesto y de este servidor.

## Licencia

MIT.
