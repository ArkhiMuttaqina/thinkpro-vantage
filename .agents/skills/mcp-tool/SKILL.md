---
name: mcp-tool
description: >-
  Use when adding, modifying, or debugging tools on the built-in localhost MCP
  server (src-tauri/src/mcp.rs), changing rmcp transport/security settings, or
  updating docs/guide/mcp.md.
---

# Built-in MCP Server (`rmcp` 3)

ThinkPro Vantage embeds a localhost-only Model Context Protocol server using
`rmcp` 3 (`StreamableHttp` transport at `/mcp`, default port `8779`). The
server is unauthenticated, so loopback binding plus explicit `Host` and
`Origin` allowlists are strict security invariants.

## Key Files

| File | Role |
|---|---|
| [src-tauri/src/mcp.rs](../../../src-tauri/src/mcp.rs) | Tool router (`#[tool_router]`), HTTP config, `Host`/`Origin` allowlists, Tauri commands, unit tests |
| [src-tauri/Cargo.toml](../../../src-tauri/Cargo.toml) | `rmcp` 3 dependency and features (`server`, `server-side-http`, `transport-streamable-http-server`, `macros`, `schemars`) |
| [src-tauri/src/lib.rs](../../../src-tauri/src/lib.rs) | Registers `mcp::get_mcp_status`, `mcp::start_mcp_server`, `mcp::stop_mcp_server` |
| [docs/guide/mcp.md](../../../docs/guide/mcp.md) | User-facing MCP setup and Available Tools table |

## Procedure: Adding or Modifying an MCP Tool

1. **Define the request struct (if the tool takes parameters):**
   - Derive `Deserialize` and `schemars::JsonSchema` with clear `#[schemars(description = "...")]` doc comments.
   - Add a dedicated validation helper (like `validate_fan_speed` or `validate_battery_thresholds`) and unit-test both valid and invalid inputs.

2. **Add the tool method inside the `#[tool_router]` impl block in `src-tauri/src/mcp.rs`:**
   - Annotate with `#[tool(description = "...")]`.
   - Delegate to existing backend modules (or read sysfs safely) rather than duplicating hardware logic.
   - Any root write must follow the `privileged-ops` skill (`thinkpro-ctl` via `pkexec`, never arbitrary shell).
   - Return concise, human-readable text or structured strings suitable for LLM consumption.

3. **Keep transport and security config intact:**
   - Route path must use the `MCP_PATH` constant (`"/mcp"`), never a hardcoded string.
   - `validate_mcp_host` must only accept `"127.0.0.1"` or `"localhost"`.
   - `build_http_config` must set BOTH `allowed_hosts(port)` (bare + port-qualified loopback) and `allowed_origins(port)` (`http://127.0.0.1:<port>`, `http://localhost:<port>`).

4. **Update documentation:**
   - Add or update the tool row in the "Available Tools" table in [docs/guide/mcp.md](../../../docs/guide/mcp.md).

## Invariants

- **Loopback only:** Never allow binding to `0.0.0.0`, `::`, or LAN IPs.
- **Never leave `allowed_origins` empty:** In `rmcp` 3, an empty `allowed_origins` disables Origin validation completely, re-opening cross-origin `no-cors` browser attacks against loopback.
- **Never revert to port `8765` or `/sse`:** Port `8765` collides with the Google OAuth callback, and SSE transport was removed in `rmcp` 3.
- **No breaking wire changes without a minor bump:** Changing transport or major `rmcp` version is a breaking change (see `release` skill).

## Verification

```bash
(cd src-tauri && cargo test mcp::tests)
```

Manual smoke test against a running instance (with MCP enabled in settings):
```bash
# Should succeed (no Origin, loopback Host):
curl -i -X POST http://127.0.0.1:8779/mcp \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"curl","version":"0.1"}}}'

# Should be rejected (foreign Origin):
curl -i -X POST http://127.0.0.1:8779/mcp \
  -H 'Origin: https://evil.example' \
  -H 'Content-Type: application/json' \
  -d '{}'
```

## Common Pitfalls

- **Hardcoding `"/mcp"` in the router:** Fails `router_path_is_not_hardcoded_alongside_the_constant`. Always reference `MCP_PATH`.
- **Missing port-qualified `Host`:** Browsers send `Host: 127.0.0.1:8779`; `allowed_hosts` must include both bare and `:port` forms.
- **MCP clients without `Origin`:** Non-browser MCP clients omit `Origin` and still work; `allowed_origins` specifically blocks cross-origin browser requests.
