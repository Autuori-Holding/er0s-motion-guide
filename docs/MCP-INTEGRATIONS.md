# MCP integrations

This document describes the local MCP integration path for EROS Motion. The existing EROS Motion server remains the source of truth for motion, scene analysis and rendering tools. External tools run as separate MCP servers and are exposed together through OpenAI's `mcpfs` developer utility.

## Current EROS Motion MCP

The binary already implements MCP over stdio:

```bash
er0s-motion-guide --mcp
```

It advertises fifteen tools:

| Tool | Purpose | Side effects |
|---|---|---|
| `list_films` | List films registered in the binary | Read-only |
| `describe_film` | Return shot, camera, lens and scene facts | Read-only |
| `describe_shot` | Describe one shot and its QA flags | Read-only |
| `render_prompt` | Build a prompt from engine-owned facts | Read-only |
| `compare_films` | Compare two films shot by shot | Read-only |
| `check` | Inspect FFmpeg, encoders and GPU availability | Read-only |
| `check_provenance` | Report asset registry author, source, licence and commercial-use gate | Read-only |
| `build_assets` | Evaluate Sculta scripts into OBJ assets | Writes generated assets |
| `render_film` | Render a film using the selected backend | Writes render output |
| `ingest_video` | Analyze a video and write a film template | Writes a template |
| `reproduce` | Run the bounded ingest/render/compare loop | Writes generated outputs |
| `from_ir` | Generate a film template from an IR file | Writes a template |
| `export_usd` | Export a shot camera as USDA | Writes an export |
| `export_otio` | Export a film cut list as OTIO | Writes an export |
| `compile_take` | Compile a motion specification to a take | Optional file output |

The server currently uses newline-delimited JSON-RPC over stdio. No HTTP listener is opened by EROS Motion. This keeps local process launch explicit and avoids exposing a network endpoint by default.

Write tools are refused until the launcher sets `ER0S_MCP_ALLOW_WRITE=1`; read-only tools still work with the default environment. `render_film`, `export_usd` and `export_otio` accept `commercial: true`, which applies the CLI `--commercial` provenance gate and blocks assets whose commercial use is unknown or denied. Every path argument is resolved inside the directory where the server starts, so absolute paths outside it, `..` components and symlinks that leave the project are rejected. Child processes started by tools stop after `ER0S_MCP_TIMEOUT_S` seconds (default 300).

## Streamable HTTP gateway (loopback + Bearer)

The same registry is available over HTTP when explicitly enabled:

```bash
export ER0S_MCP_HTTP_TOKEN="$(openssl rand -hex 24)"   # at least 16 chars, never committed
export ER0S_MCP_LOG="$HOME/.cache/er0s-mcp.jsonl"      # optional structured JSONL call log
er0s-motion-guide --mcp-http 7789
```

`POST http://127.0.0.1:7789/mcp` accepts one JSON-RPC request or a batch, requires `Authorization: Bearer <token>`, caps request bodies at 1 MiB, sets 10 s socket timeouts and never binds outside loopback. The server exposes `tools/list`, `tools/call`, `resources/list`, `resources/templates/list`, `resources/read` (film facts as `er0s://film/<name>/facts` and Markdown guides such as `er0s://docs/shorts-soglia-9`), `logging/setLevel` and `ping`; notifications return `202 Accepted`, malformed JSON returns `-32700`. Every tool call and HTTP request is logged with timestamp, tool name, ok flag, argument keys (never values), duration and status to stderr and, when `ER0S_MCP_LOG` is set, to a JSONL file. Write tools still require `ER0S_MCP_ALLOW_WRITE=1`; `--mcp` over stdio remains the default local transport.

## OpenAI MCPFS

MCPFS can expose multiple MCP servers as one read-only filesystem. It maps tools, resources and skills to files, and tool files can be invoked as commands. It supports local stdio servers and Streamable HTTP servers.

Upstream: [openai/mcpfs](https://github.com/openai/mcpfs).

**Status and safety:** upstream describes MCPFS as a developer demo, not production-ready software. Use it only with trusted servers in a local development environment. The filesystem view is read-only, but invoking a tool can still modify a project, start a render or change a remote system. The mount is not a security sandbox.

### Build MCPFS on Linux

Install the FUSE 3 runtime and the build prerequisites documented upstream. Then build from a reviewed checkout:

```bash
git clone https://github.com/openai/mcpfs.git
cd mcpfs
cargo build --workspace --locked --release
```

The FUSE adapter is `target/release/mcpfs-fusefs`. Keep the checkout and binary pinned to a reviewed revision for repeatable environments. Do not pipe an unreviewed installer into a privileged shell.

### Mount EROS Motion and Sculta

Build EROS Motion and make sure its release binary is available. The project CI package already stages the separate `sculta` and `sculta-mcp` executables and verifies the Sculta release archive checksum.

```bash
MCPFS_BIN="$HOME/src/mcpfs/target/release/mcpfs-fusefs" \
EROS_BIN="$PWD/target/release/er0s-motion-guide" \
SCULTA_MCP_BIN="$PWD/dist/er0s-motion-guide/sculta-mcp" \
bash scripts/mount-mcpfs.sh "$HOME/mnt/eros"
```

The launcher mounts these server namespaces:

- `motion/tools/`: tools exposed by `er0s-motion-guide --mcp`.
- `sculta/tools/`: Sculta's native `sculta-mcp` server, when its binary is available.

Sculta v0.4.7 exposes `eval`, `inspect`, `tx` and `export`. Its server is a separate process and remains separately licensed. EROS Motion does not copy or link Sculta's MCP implementation into its Rust binary.

Unmount when finished:

```bash
fusermount3 -u -- "$HOME/mnt/eros"
```

### Add Blender MCP

The Blender Lab integration is a separate stdio server. It requires the Blender MCP add-on to be installed and enabled in the Blender instance for live-scene tools to work.

The upstream setup currently documents this command shape:

```bash
git clone https://projects.blender.org/lab/blender_mcp.git "$HOME/blender_mcp"
```

After installing the Blender add-on and confirming the server starts, append this server to the launcher command:

```bash
--server blender stdio:// \
  --command uv --directory "$HOME/blender_mcp/mcp" run blender-mcp
```

Example:

```bash
bash scripts/mount-mcpfs.sh "$HOME/mnt/eros" \
  --server blender stdio:// \
  --command uv --directory "$HOME/blender_mcp/mcp" run blender-mcp
```

The Blender MCP integration can execute Python code inside Blender. Its upstream documentation warns that generated code is not guarded against destructive actions or data exfiltration. Use a disposable project and a dedicated Blender profile. Never attach an untrusted agent to a production project.

Upstream: [Blender Lab MCP server](https://www.blender.org/lab/mcp-server/) · [source](https://projects.blender.org/lab/blender_mcp).

### Add Unreal Engine MCP

Unreal Engine 5.9 documents an MCP server hosted by the editor. Its default local endpoint is:

```text
http://127.0.0.1:8000/mcp
```

Enable the Unreal MCP and All Toolsets plugins, start the editor and confirm the server is listening before mounting it:

```bash
bash scripts/mount-mcpfs.sh "$HOME/mnt/eros" \
  --server unreal http://127.0.0.1:8000/mcp
```

Unreal MCP is documented as experimental. Keep the endpoint bound to loopback unless a separately reviewed authentication and network policy is in place.

Upstream: [Epic Unreal MCP documentation](https://dev.epicgames.com/documentation/unreal-engine/unreal-mcp-in-unreal-editor).

### Connect another MCP server

MCPFS accepts repeated `--server NAME URI` arguments. For local processes, provide `--command` and its argv. For remote services, use Streamable HTTP. If a bearer token is required, use HTTPS and an environment variable:

```bash
--server service https://host.example/mcp \
  --bearer-token-env SERVICE_MCP_TOKEN
```

Do not put credentials in the command line, repository, MCP server description or shell history. Do not send bearer tokens over plain HTTP.

## Operational boundaries

1. **Keep the boundary explicit.** EROS Motion owns its renderer and motion logic. Blender, Sculta, Unreal and remote services remain separate processes or endpoints.
2. **Use least privilege.** Give each MCP server access only to the project directory and assets it needs. Review write-capable tools before exposing them to agents. Start EROS Motion inside the project and set `ER0S_MCP_ALLOW_WRITE=1` only for the session that must render or write.
3. **Keep network access local by default.** Unreal's default endpoint is loopback. Use HTTPS for remote MCP servers and keep bearer tokens in the environment or a secret manager.
4. **Do not assume read-only means harmless.** MCPFS exposes tool calls as executable files. A tool can still mutate external state.
5. **Treat upstream licenses separately.** Sculta and Blender MCP have GPL-3.0-or-later licensing. They are connected as separate processes here; this repository does not repackage their source code as part of the EROS MCP implementation.
6. **Do not treat MCPFS as a production gateway.** It is useful for developer workflows and agent filesystem access, but its upstream project explicitly says it is not production-ready.

## Scope of this integration

This change does not add a public HTTP server to EROS Motion, does not install Blender or Unreal, and does not change a user's IDE configuration. It provides a reproducible local mount path and documented server wiring. Each external application must be installed, started and reviewed independently.
