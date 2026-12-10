# AI Integration (MCP Server)

ThinkPro Vantage includes a built-in MCP (Model Context Protocol) server that exposes system controls to AI assistants.

![AI Integration](/screenshots/ai_mcp.png)




::: warning Transport, endpoint and port all changed
The server now speaks **Streamable HTTP** at `/mcp`, not SSE at `/sse`. The rmcp
library removed its SSE server transport, and Streamable HTTP is where the fix
for a DNS-rebinding advisory landed — it validates `Host` and `Origin`, which
stops a page you visit from reaching the server on loopback.

The default port is now **8779**, not 8765, which collided with the Google Drive
sign-in callback and made sign-in silently never complete while the MCP server
was running.

Existing client configs need all three: `--transport http` and
`http://127.0.0.1:8779/mcp`.
:::

## What is MCP?

[Model Context Protocol](https://modelcontextprotocol.io) is a standard protocol that lets AI assistants interact with external tools. ThinkPro Vantage implements an MCP server so AI tools can monitor and control your ThinkPad settings.

## Available Tools

| Tool | Description |
|------|-------------|
| `get_system_overview` | Full ThinkPad model/BIOS, CPU, GPU, memory, storage, and battery snapshot |
| `get_system_monitor` | Live per-core CPU usage, load averages, disks, network I/O, and top processes |
| `get_gpu_info` | GPU telemetry (clock, load, temp, power, VRAM, DPM level) |
| `get_fan_status` | Fan speed (RPM), level, status |
| `set_fan_speed` | Set auto, full-speed, or level 0-7 |
| `get_fan_curve` | Read automated temperature-to-fan-level curve and active mode |
| `set_fan_curve` | Configure and enable/disable the automated fan curve |
| `get_cpu_temperature` | All thermal zone readings |
| `get_battery_info` | Status, capacity, health, thresholds |
| `set_battery_thresholds` | Set charge start/stop percentages |
| `get_cpu_info` | Governor, frequency range, Intel/AMD turbo boost status |
| `set_cpu_governor` | Switch CPU scaling governor (`powersave`, `performance`, etc.) |
| `set_turbo_boost` | Enable or disable Intel Turbo Boost / AMD Core Performance Boost |
| `get_power_profile` | Active and available system power profiles |
| `set_power_profile` | Switch power profile (`low-power`, `balanced`, `performance`) |
| `get_clock_limits` | CPU clock bounds, frequency ladder, efficiency knee, and GPU clock ceilings |
| `set_gpu_clock_limit` | Cap or clear AMD GPU max clock level per `AC`, `BAT`, or `SAV` |
| `get_memory_info` | RAM usage details |
| `get_system_info` | Hostname, kernel, OS, CPU model |
| `diagnose_power_management` | Run Power Doctor & ownership arbiter for daemon conflicts and warnings |
| `get_tlp_settings` | Inspect effective TLP settings, provenance, and config warnings |
| `preview_tlp_changes` | Validate and dry-run preview TLP drop-in edits without modifying files |
| `get_security_status` | ClamAV antivirus status, PAM health, and fingerprint biometric overview |

## Setup

Start the MCP server from the app's MCP page, then configure your AI tool:

### Claude Code

```bash
claude mcp add --transport http thinkpro-vantage http://127.0.0.1:8779/mcp
```

Or add to `.mcp.json` in your project:

```json
{
  "mcpServers": {
    "thinkpro-vantage": {
      "type": "http",
      "url": "http://127.0.0.1:8779/mcp"
    }
  }
}
```

### Claude Desktop

Add to `~/.config/Claude/claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "thinkpro-vantage": {
      "url": "http://127.0.0.1:8779/mcp"
    }
  }
}
```

### Cursor

Add to `.cursor/mcp.json` (project) or `~/.cursor/mcp.json` (global):

```json
{
  "mcpServers": {
    "thinkpro-vantage": {
      "url": "http://127.0.0.1:8779/mcp"
    }
  }
}
```

### Windsurf

Add to `~/.codeium/windsurf/mcp_config.json`:

```json
{
  "mcpServers": {
    "thinkpro-vantage": {
      "url": "http://127.0.0.1:8779/mcp"
    }
  }
}
```

### LM Studio

Add to `~/.lmstudio/mcp.json`:

```json
{
  "mcpServers": {
    "thinkpro-vantage": {
      "url": "http://127.0.0.1:8779/mcp"
    }
  }
}
```

Or in the app: switch to the **Program** tab, click **Install**, then **Edit mcp.json**.

### ChatGPT Desktop

In ChatGPT Desktop, click your profile > **Settings** > **Connectors** > **Advanced settings**, enable **Developer mode**, then go back to Connectors and click **Create**:

- **Name**: ThinkPro Vantage
- **Server URL**: `http://127.0.0.1:8779/mcp`

::: info
Requires ChatGPT Desktop with MCP support (Plus/Team/Enterprise).
:::

### Other Tools

For any MCP-compatible client, configure a Streamable HTTP server with URL `http://127.0.0.1:8779/mcp`.
