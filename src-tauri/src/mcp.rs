use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::ServerConfig;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{schemars, tool, tool_handler, tool_router, ServerHandler};
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::SocketAddr;
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Default port for the MCP server.
pub const DEFAULT_MCP_PORT: u16 = 8779;

const VALID_FAN_SPEEDS: &[&str] = &["auto", "full-speed", "0", "1", "2", "3", "4", "5", "6", "7"];

fn validate_fan_speed(speed: &str) -> Option<String> {
    if VALID_FAN_SPEEDS.contains(&speed) {
        None
    } else {
        Some(format!(
            "Invalid speed '{}'. Use: auto, full-speed, or 0-7",
            speed
        ))
    }
}

fn validate_battery_thresholds(start: u32, stop: u32) -> Option<String> {
    if start >= stop {
        Some("Start must be less than stop".into())
    } else if stop > 100 {
        Some("Thresholds must be 0-100".into())
    } else {
        None
    }
}

fn validate_gpu_source(source: &str) -> Result<crate::settings::GpuPowerSource, String> {
    match source.trim().to_ascii_uppercase().as_str() {
        "AC" | "PRF" => Ok(crate::settings::GpuPowerSource::Ac),
        "BAT" | "BAL" => Ok(crate::settings::GpuPowerSource::Bat),
        "SAV" => Ok(crate::settings::GpuPowerSource::Sav),
        other => Err(format!(
            "Invalid GPU power source '{}'. Use: AC, BAT, or SAV",
            other
        )),
    }
}

fn validate_fan_curve_points(
    points: &[FanCurvePointInput],
) -> Result<Vec<crate::fan_curve::CurvePoint>, String> {
    if points.is_empty() {
        return Err("Fan curve requires at least 1 point".into());
    }
    if points.len() > 16 {
        return Err("Fan curve supports at most 16 points".into());
    }
    let mut validated: Vec<crate::fan_curve::CurvePoint> = Vec::with_capacity(points.len());
    for point in points {
        if !(20..=105).contains(&point.temp) {
            return Err(format!(
                "Temperature {}°C out of range (must be 20-105°C)",
                point.temp
            ));
        }
        if !(0..=7).contains(&point.level) {
            return Err(format!(
                "Fan level {} out of range (must be 0-7)",
                point.level
            ));
        }
        validated.push(crate::fan_curve::CurvePoint {
            temp: point.temp,
            level: point.level,
        });
    }
    validated.sort_by_key(|p| p.temp);
    for pair in validated.windows(2) {
        if pair[0].temp == pair[1].temp {
            return Err(format!("Duplicate temperature point: {}°C", pair[0].temp));
        }
    }
    Ok(validated)
}

/// Loopback only. `0.0.0.0` is deliberately rejected: this server exposes fan and
/// battery control with no authentication, so binding it to a routable interface
/// hands hardware control to anyone on the network.
///
/// Note this does NOT close the DNS-rebinding / cross-origin CSRF vector against
/// loopback — a malicious page can still POST to 127.0.0.1 from the user's browser.
/// Closing that needs Host+Origin allowlisting, which rmcp 0.1.5 gives us no seam
/// to add (SseServer::serve_with_config builds its router internally). See task #1.
fn validate_mcp_host(host: &str) -> Option<String> {
    if host != "127.0.0.1" && host != "localhost" {
        Some("Host must be 127.0.0.1 or localhost. Binding to other interfaces is not allowed: the MCP server is unauthenticated.".into())
    } else {
        None
    }
}

fn resolve_bind_host(host: &str) -> &str {
    if host == "localhost" {
        "127.0.0.1"
    } else {
        host
    }
}

// -- Shared state for managing the MCP server lifecycle --

/// The path the Streamable HTTP transport is mounted at.
///
/// Exposed so the client-config snippets shown in the UI are generated from the
/// same value the router is built with. They were hardcoded to `/sse`, left over
/// from rmcp 0.1.5's SSE transport, and rmcp 3 serves nothing there — so anyone
/// pasting the displayed config got a 404 on every connection.
pub const MCP_PATH: &str = "/mcp";

pub struct McpServerState {
    cancel_token: Option<CancellationToken>,
    pub host: String,
    pub port: u16,
}

impl Default for McpServerState {
    fn default() -> Self {
        Self {
            cancel_token: None,
            host: "127.0.0.1".to_string(),
            port: DEFAULT_MCP_PORT,
        }
    }
}

pub type McpState = Arc<Mutex<McpServerState>>;

// -- API response --

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<String>,
}

// -- MCP tool request types --

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetFanSpeedRequest {
    #[schemars(description = "Fan speed: auto, full-speed, or 0-7")]
    pub speed: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetBatteryThresholdsRequest {
    #[schemars(description = "Start charging below this percentage (0-100)")]
    pub start: u32,
    #[schemars(description = "Stop charging above this percentage (0-100)")]
    pub stop: u32,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetPowerProfileRequest {
    #[schemars(description = "Power profile name, e.g. 'low-power', 'balanced', or 'performance'")]
    pub profile: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetCpuGovernorRequest {
    #[schemars(description = "CPU scaling governor name, e.g. 'powersave' or 'performance'")]
    pub governor: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetTurboBoostRequest {
    #[schemars(
        description = "Enable (true) or disable (false) CPU Turbo Boost / Core Performance Boost"
    )]
    pub enabled: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetGpuClockLimitRequest {
    #[schemars(description = "Power source column: 'AC', 'BAT', or 'SAV'")]
    pub source: String,
    #[schemars(
        description = "DPM SCLK level index to cap at (0..N), or null/omitted to clear the cap"
    )]
    pub level: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FanCurvePointInput {
    #[schemars(description = "Temperature threshold in degrees Celsius (20-105)")]
    pub temp: i32,
    #[schemars(description = "Target ThinkPad fan level (0-7)")]
    pub level: i32,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetFanCurveRequest {
    #[schemars(description = "Whether the automated fan curve should be active")]
    pub enabled: bool,
    #[schemars(
        description = "Temperature-to-fan-level points (optional when only toggling enabled)"
    )]
    pub points: Option<Vec<FanCurvePointInput>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GetTlpSettingsRequest {
    #[schemars(description = "Optional substring filter on TLP key name (case-insensitive)")]
    pub query: Option<String>,
    #[schemars(
        description = "When true, return only settings modified in /etc/tlp.d or /etc/tlp.conf"
    )]
    pub only_changed: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TlpChangeInput {
    #[schemars(description = "TLP parameter name, e.g. 'CPU_BOOST_ON_PRF'")]
    pub key: String,
    #[schemars(description = "New value, or empty string '' to remove the key from the drop-in")]
    pub value: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PreviewTlpChangesRequest {
    #[schemars(description = "List of TLP parameter changes to validate and preview")]
    pub changes: Vec<TlpChangeInput>,
}

// -- MCP Server handler --

#[derive(Debug, Clone)]
struct ThinkProVantageHandler {
    app: Option<AppHandle>,
}

impl ThinkProVantageHandler {
    fn require_app(&self) -> Result<&AppHandle, String> {
        self.app
            .as_ref()
            .ok_or_else(|| "Application handle is unavailable in this server context.".to_string())
    }
}

#[tool_router]
impl ThinkProVantageHandler {
    #[tool(description = "Get ThinkPad fan status: speed (RPM), level, and status")]
    fn get_fan_status(&self) -> String {
        fs::read_to_string("/proc/acpi/ibm/fan").unwrap_or_else(|e| format!("Error: {}", e))
    }

    #[tool(
        description = "Set ThinkPad fan speed. Values: 'auto', 'full-speed', or '0' through '7'"
    )]
    fn set_fan_speed(&self, Parameters(req): Parameters<SetFanSpeedRequest>) -> String {
        if let Some(err) = validate_fan_speed(&req.speed) {
            return err;
        }
        let command = format!("level {}", req.speed);
        if fs::write("/proc/acpi/ibm/fan", &command).is_ok() {
            return format!("Fan speed set to: {}", req.speed);
        }
        if let Some(helper) = crate::fan_control::helper_path() {
            match Command::new("pkexec").arg(helper).arg(&command).output() {
                Ok(o) if o.status.success() => return format!("Fan speed set to: {}", req.speed),
                Ok(o) => return format!("Failed: {}", String::from_utf8_lossy(&o.stderr)),
                Err(e) => return format!("Error: {}", e),
            }
        }
        "No permission. Grant permissions in ThinkPro Vantage first.".into()
    }

    #[tool(description = "Get automated fan curve configuration, enabled state, and active mode")]
    fn get_fan_curve(&self) -> String {
        let app = match self.require_app() {
            Ok(app) => app,
            Err(err) => return err,
        };
        let state = app.state::<crate::fan_curve::FanCurveState>();
        let Ok(guard) = state.lock() else {
            return "Failed to lock fan curve state".into();
        };
        let points = guard
            .curve_config
            .points
            .iter()
            .map(|p| format!("{}°C -> level {}", p.temp, p.level))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "Enabled: {}\nActive Mode: {:?}\nPoints: {}",
            guard.curve_config.enabled, guard.mode, points
        )
    }

    #[tool(
        description = "Configure and enable/disable the automated temperature-based fan curve (points: [{temp, level}])"
    )]
    fn set_fan_curve(&self, Parameters(req): Parameters<SetFanCurveRequest>) -> String {
        let app = match self.require_app() {
            Ok(app) => app,
            Err(err) => return err,
        };
        let parsed_points = match req.points {
            Some(ref pts) => match validate_fan_curve_points(pts) {
                Ok(valid) => Some(valid),
                Err(err) => return err,
            },
            None => None,
        };
        let state = app.state::<crate::fan_curve::FanCurveState>();
        let Ok(mut guard) = state.lock() else {
            return "Failed to lock fan curve state".into();
        };
        if let Some(points) = parsed_points {
            guard.curve_config.points = points;
        }
        guard.curve_config.enabled = req.enabled;
        if req.enabled {
            guard.mode = crate::fan_curve::FanTargetMode::Curve;
        } else if guard.mode == crate::fan_curve::FanTargetMode::Curve {
            guard.mode = crate::fan_curve::FanTargetMode::Auto;
        }
        if let Err(err) = crate::fan_curve::save_config_to_store(app, &guard.curve_config) {
            return format!("Updated in memory, but failed to persist: {}", err);
        }
        format!(
            "Fan curve {} ({} points)",
            if guard.curve_config.enabled {
                "enabled"
            } else {
                "disabled"
            },
            guard.curve_config.points.len()
        )
    }

    #[tool(description = "Get CPU temperature readings from all thermal zones")]
    fn get_cpu_temperature(&self) -> String {
        let mut temps = Vec::new();
        for i in 0..10 {
            let path = format!("/sys/class/thermal/thermal_zone{}/temp", i);
            let type_path = format!("/sys/class/thermal/thermal_zone{}/type", i);
            if let (Ok(t), Ok(n)) = (fs::read_to_string(&path), fs::read_to_string(&type_path)) {
                if let Ok(m) = t.trim().parse::<i32>() {
                    temps.push(format!("{}: {:.1}°C", n.trim(), m as f64 / 1000.0));
                }
            }
        }
        if temps.is_empty() {
            "No thermal zones found".into()
        } else {
            temps.join("\n")
        }
    }

    #[tool(description = "Get battery information: status, capacity, health, charge thresholds")]
    fn get_battery_info(&self) -> String {
        let bat = "/sys/class/power_supply/BAT0";
        if !std::path::Path::new(bat).exists() {
            return "No battery found".into();
        }
        let r = |f: &str| {
            fs::read_to_string(format!("{}/{}", bat, f))
                .map(|s| s.trim().to_string())
                .unwrap_or("N/A".into())
        };
        let read_path = |p: &str| {
            fs::read_to_string(p)
                .map(|s| s.trim().to_string())
                .unwrap_or("N/A".into())
        };
        let (start, stop) = match crate::battery::threshold_paths() {
            Some((s, e)) => (read_path(&s), read_path(&e)),
            None => ("N/A".into(), "N/A".into()),
        };

        format!(
            "Status: {}\nCapacity: {}%\nCycle Count: {}\nTechnology: {}\nStart Threshold: {}%\nStop Threshold: {}%",
            r("status"), r("capacity"), r("cycle_count"), r("technology"),
            start, stop,
        )
    }

    #[tool(description = "Set battery charge thresholds (start and stop percentages)")]
    fn set_battery_thresholds(
        &self,
        Parameters(req): Parameters<SetBatteryThresholdsRequest>,
    ) -> String {
        if let Some(err) = validate_battery_thresholds(req.start, req.stop) {
            return err;
        }
        let Some((start_path, stop_path)) = crate::battery::threshold_paths() else {
            return "This machine exposes no battery charge threshold controls.".to_string();
        };

        let mut r = Vec::new();
        match fs::write(&stop_path, req.stop.to_string()) {
            Ok(_) => r.push(format!("Stop set to {}%", req.stop)),
            Err(e) => r.push(format!("Stop failed: {}", e)),
        }
        match fs::write(&start_path, req.start.to_string()) {
            Ok(_) => r.push(format!("Start set to {}%", req.start)),
            Err(e) => r.push(format!("Start failed: {}", e)),
        }
        r.join("\n")
    }

    #[tool(
        description = "Get CPU information: governor, frequency range, available governors, and turbo boost status"
    )]
    fn get_cpu_info(&self) -> String {
        let mut info = Vec::new();
        if let Some(cpu) = crate::performance::get_cpu_info().data {
            if !cpu.governor.is_empty() {
                info.push(format!("Governor: {}", cpu.governor));
            }
            info.push(format!(
                "Frequency: {} MHz (range {}-{} MHz)",
                cpu.current_freq, cpu.min_freq, cpu.max_freq
            ));
            if !cpu.available_governors.is_empty() {
                info.push(format!("Available: {}", cpu.available_governors.join(" ")));
            }
        }
        let turbo = crate::performance::get_turbo_boost_status();
        if let Some(enabled) = turbo.data {
            info.push(format!(
                "Turbo Boost: {}",
                if enabled { "Enabled" } else { "Disabled" }
            ));
        }
        if info.is_empty() {
            "No CPU info".into()
        } else {
            info.join("\n")
        }
    }

    #[tool(description = "Set the CPU scaling governor (e.g. 'powersave' or 'performance')")]
    async fn set_cpu_governor(&self, Parameters(req): Parameters<SetCpuGovernorRequest>) -> String {
        let resp = crate::performance::set_cpu_governor(req.governor).await;
        if resp.success {
            resp.data.unwrap_or_else(|| "CPU governor updated".into())
        } else {
            resp.error
                .unwrap_or_else(|| "Failed to set CPU governor".into())
        }
    }

    #[tool(description = "Enable or disable CPU Turbo Boost / AMD Core Performance Boost")]
    async fn set_turbo_boost(&self, Parameters(req): Parameters<SetTurboBoostRequest>) -> String {
        let resp = crate::performance::set_turbo_boost(req.enabled).await;
        if resp.success {
            resp.data.unwrap_or_else(|| "Turbo boost updated".into())
        } else {
            resp.error
                .unwrap_or_else(|| "Failed to set turbo boost".into())
        }
    }

    #[tool(
        description = "Get the active power profile and available profiles (via TLP/power-profiles-daemon)"
    )]
    fn get_power_profile(&self) -> String {
        let resp = crate::performance::get_power_profile();
        match resp.data {
            Some(p) => format!(
                "Current: {}\nAvailable: {}",
                p.current,
                p.available.join(", ")
            ),
            None => resp
                .error
                .unwrap_or_else(|| "Power profile unavailable".into()),
        }
    }

    #[tool(
        description = "Switch the system power profile (e.g. 'low-power', 'balanced', 'performance')"
    )]
    async fn set_power_profile(
        &self,
        Parameters(req): Parameters<SetPowerProfileRequest>,
    ) -> String {
        let resp = crate::performance::set_power_profile(req.profile).await;
        if resp.success {
            resp.data.unwrap_or_else(|| "Power profile updated".into())
        } else {
            resp.error
                .unwrap_or_else(|| "Failed to set power profile".into())
        }
    }

    #[tool(
        description = "Get CPU clock bounds, frequency ladder, efficiency knee, and AMD GPU clock levels/ceilings"
    )]
    async fn get_clock_limits(&self) -> String {
        let app = match self.require_app() {
            Ok(app) => app.clone(),
            Err(err) => return err,
        };
        let resp = crate::performance::get_clock_limits(app).await;
        match resp.data {
            Some(data) => serde_json::to_string_pretty(&data)
                .unwrap_or_else(|e| format!("Serialization error: {}", e)),
            None => resp
                .error
                .unwrap_or_else(|| "Clock limits unavailable".into()),
        }
    }

    #[tool(
        description = "Cap or clear the AMD GPU maximum clock level for a power source ('AC', 'BAT', or 'SAV'). Omit level to clear."
    )]
    async fn set_gpu_clock_limit(
        &self,
        Parameters(req): Parameters<SetGpuClockLimitRequest>,
    ) -> String {
        let app = match self.require_app() {
            Ok(app) => app.clone(),
            Err(err) => return err,
        };
        let source = match validate_gpu_source(&req.source) {
            Ok(s) => s,
            Err(err) => return err,
        };
        let resp = match req.level {
            Some(level) => crate::performance::set_gpu_clock_level(app, source, level).await,
            None => crate::performance::clear_gpu_clock_cap(app, source).await,
        };
        if resp.success {
            resp.data
                .unwrap_or_else(|| "GPU clock limit updated".into())
        } else {
            resp.error
                .unwrap_or_else(|| "Failed to update GPU clock limit".into())
        }
    }

    #[tool(
        description = "Get GPU telemetry (name, driver, clock, load, temperature, power, VRAM, DPM level)"
    )]
    async fn get_gpu_info(&self) -> String {
        let resp = crate::overview::get_system_overview().await;
        match resp.data.and_then(|o| o.gpu) {
            Some(gpu) => serde_json::to_string_pretty(&gpu)
                .unwrap_or_else(|e| format!("Serialization error: {}", e)),
            None => "No GPU telemetry reported".into(),
        }
    }

    #[tool(description = "Get system memory usage")]
    fn get_memory_info(&self) -> String {
        fs::read_to_string("/proc/meminfo")
            .map(|c| c.lines().take(5).collect::<Vec<_>>().join("\n"))
            .unwrap_or_else(|e| format!("Error: {}", e))
    }

    #[tool(description = "Get system information: hostname, kernel, OS, CPU model")]
    fn get_system_info(&self) -> String {
        let mut info = Vec::new();
        if let Ok(v) = fs::read_to_string("/etc/hostname") {
            info.push(format!("Hostname: {}", v.trim()));
        }
        if let Ok(v) = fs::read_to_string("/proc/sys/kernel/osrelease") {
            info.push(format!("Kernel: {}", v.trim()));
        }
        if let Ok(v) = fs::read_to_string("/etc/os-release") {
            for l in v.lines() {
                if l.starts_with("PRETTY_NAME=") {
                    info.push(format!(
                        "OS: {}",
                        l.trim_start_matches("PRETTY_NAME=").trim_matches('"')
                    ));
                    break;
                }
            }
        }
        if let Ok(v) = fs::read_to_string("/proc/cpuinfo") {
            for l in v.lines() {
                if let Some((_, rest)) = l.split_once("model name") {
                    if let Some((_, name)) = rest.split_once(':') {
                        info.push(format!("CPU: {}", name.trim()));
                        break;
                    }
                }
            }
        }
        if info.is_empty() {
            "No system info".into()
        } else {
            info.join("\n")
        }
    }

    #[tool(
        description = "Get full hardware overview: ThinkPad model/BIOS, CPU, GPU, memory, storage, and battery/AC telemetry"
    )]
    async fn get_system_overview(&self) -> String {
        let resp = crate::overview::get_system_overview().await;
        match resp.data {
            Some(overview) => serde_json::to_string_pretty(&overview)
                .unwrap_or_else(|e| format!("Serialization error: {}", e)),
            None => resp
                .error
                .unwrap_or_else(|| "System overview unavailable".into()),
        }
    }

    #[tool(
        description = "Get real-time system monitor stats: per-core CPU%, load averages, RAM/swap, disks, network I/O, and top processes"
    )]
    async fn get_system_monitor(&self) -> String {
        let resp = crate::monitor::get_system_monitor().await;
        match resp.data {
            Some(mon) => serde_json::to_string_pretty(&mon)
                .unwrap_or_else(|e| format!("Serialization error: {}", e)),
            None => resp
                .error
                .unwrap_or_else(|| "System monitor unavailable".into()),
        }
    }

    #[tool(
        description = "Run Power Doctor & ownership arbiter: inspect daemon conflicts (TLP, power-profiles-daemon, lactd, scx_loader), config warnings, and remedies"
    )]
    async fn diagnose_power_management(&self) -> String {
        let owners = crate::power::arbiter::power_owners().data;
        let doctor = crate::power::doctor::power_doctor().await.data;
        serde_json::to_string_pretty(&serde_json::json!({
            "ownership": owners,
            "diagnosis": doctor,
        }))
        .unwrap_or_else(|e| format!("Serialization error: {}", e))
    }

    #[tool(
        description = "Inspect effective TLP configuration and provenance (filterable by key substring or changed-from-default)"
    )]
    fn get_tlp_settings(&self, Parameters(req): Parameters<GetTlpSettingsRequest>) -> String {
        let cfg = crate::power::tlp::tlp_config();
        let Some(data) = cfg.data else {
            return cfg
                .error
                .unwrap_or_else(|| "TLP configuration unavailable".into());
        };
        if !data.available {
            return data.reason.unwrap_or_else(|| "TLP is not installed".into());
        }
        let query = req.query.as_deref().map(|q| q.trim().to_ascii_uppercase());
        let only_changed = req.only_changed.unwrap_or(false);
        let mut rows = Vec::new();
        for (key, value) in &data.values {
            if let Some(ref q) = query {
                if !q.is_empty() && !key.contains(q) {
                    continue;
                }
            }
            let prov = data.provenance.get(key);
            if only_changed && prov.map(|p| p.origin.as_str()) == Some("defaults") {
                continue;
            }
            rows.push(serde_json::json!({
                "key": key,
                "value": value,
                "origin": prov.map(|p| p.origin.as_str()).unwrap_or("unknown"),
                "path": prov.map(|p| p.path.as_str()).unwrap_or(""),
                "line": prov.map(|p| p.line).unwrap_or(0),
            }));
        }
        let total = rows.len();
        const MAX_ROWS: usize = 60;
        let truncated = total > MAX_ROWS;
        rows.truncate(MAX_ROWS);
        serde_json::to_string_pretty(&serde_json::json!({
            "total_matching": total,
            "truncated": truncated,
            "warnings": data.warnings,
            "settings": rows,
        }))
        .unwrap_or_else(|e| format!("Serialization error: {}", e))
    }

    #[tool(
        description = "Validate and dry-run preview proposed TLP drop-in changes against the host TLP schema and /etc/tlp.conf overrides"
    )]
    async fn preview_tlp_changes(
        &self,
        Parameters(req): Parameters<PreviewTlpChangesRequest>,
    ) -> String {
        let changes: Vec<crate::power::writer::Change> = req
            .changes
            .into_iter()
            .map(|c| crate::power::writer::Change {
                key: c.key,
                value: c.value,
            })
            .collect();
        let resp = crate::power::writer::power_preview_changes(changes).await;
        match resp.data {
            Some(preview) => serde_json::to_string_pretty(&preview)
                .unwrap_or_else(|e| format!("Serialization error: {}", e)),
            None => resp.error.unwrap_or_else(|| "TLP preview failed".into()),
        }
    }

    #[tool(
        description = "Get security and biometric status: ClamAV antivirus, PAM authentication health, and fingerprint reader overview"
    )]
    async fn get_security_status(&self) -> String {
        let av = crate::security::get_security_status().await.data;
        let pam = crate::pam::check_pam_health();
        let bio = crate::biometrics::get_biometric_overview();
        serde_json::to_string_pretty(&serde_json::json!({
            "antivirus": av,
            "pam": pam,
            "biometrics": bio,
        }))
        .unwrap_or_else(|e| format!("Serialization error: {}", e))
    }
}

/// Hosts this server accepts in an inbound `Host` header.
///
/// rmcp defaults to loopback, which is what closes DNS rebinding. Naming the
/// port-qualified forms too, because a browser sends `Host: 127.0.0.1:8779`.
fn allowed_hosts(port: u16) -> Vec<String> {
    vec![
        "localhost".to_string(),
        format!("localhost:{}", port),
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{}", port),
    ]
}

/// Browser origins this server accepts.
///
/// rmcp leaves `allowed_origins` EMPTY by default, and empty means Origin
/// validation is disabled entirely -- so this has to be set explicitly or the
/// cross-origin hole stays open. A Host check alone is not enough: a page can
/// fetch the loopback endpoint with mode:'no-cors', the Host header matches
/// because the request really is going to 127.0.0.1, and only the Origin reveals
/// that another site initiated it.
///
/// Listing only our own origins means a genuine MCP client -- which is not a
/// browser and sends no Origin at all -- still works, while anything originating
/// in a browser tab is rejected unless it is truly same-origin.
fn allowed_origins(port: u16) -> Vec<String> {
    vec![
        format!("http://127.0.0.1:{}", port),
        format!("http://localhost:{}", port),
    ]
}

fn build_http_config(port: u16, ct: CancellationToken) -> StreamableHttpServerConfig {
    StreamableHttpServerConfig::default()
        .with_cancellation_token(ct)
        .with_allowed_hosts(allowed_hosts(port))
        .with_allowed_origins(allowed_origins(port))
}

/// Written out rather than relying on `#[tool_router(server_handler)]`, which
/// generates a default ServerHandler and would silently drop the instructions
/// the client shows to its model.
#[tool_handler]
impl ServerHandler for ThinkProVantageHandler {
    fn get_info(&self) -> ServerConfig {
        // ServerConfig is non-exhaustive, so build from Default and set the one
        // field we care about.
        let mut info = ServerConfig::default();
        info.instructions = Some(
            "ThinkPro Vantage MCP Server - monitor and control ThinkPad hardware: \
             system overview and live monitor, fan speed and automated fan curves, \
             CPU governor/turbo boost/temperatures, power profiles, CPU/GPU clock limits, \
             battery info and charge thresholds, TLP diagnostics/config preview, \
             and security/PAM/biometric status."
                .into(),
        );
        info
    }
}

// -- Tauri commands --

#[derive(Debug, Serialize, Deserialize)]
pub struct McpStatus {
    pub running: bool,
    pub host: String,
    pub port: u16,
    /// Reported so the UI builds its client-config snippets from the path the
    /// router actually serves, rather than a second copy that can drift from it.
    pub path: String,
}

#[tauri::command]
pub async fn get_mcp_status(
    state: tauri::State<'_, McpState>,
) -> Result<ApiResponse<McpStatus>, String> {
    let s = state.lock().await;
    Ok(ApiResponse {
        success: true,
        data: Some(McpStatus {
            running: s.cancel_token.is_some(),
            host: s.host.clone(),
            port: s.port,
            path: MCP_PATH.to_string(),
        }),
        error: None,
    })
}

#[tauri::command]
pub async fn start_mcp_server(
    app: AppHandle,
    state: tauri::State<'_, McpState>,
    host: String,
    port: u16,
) -> Result<ApiResponse<String>, String> {
    let mut s = state.lock().await;

    if s.cancel_token.is_some() {
        return Ok(ApiResponse {
            success: false,
            data: None,
            error: Some("MCP server is already running".into()),
        });
    }

    if let Some(err) = validate_mcp_host(&host) {
        return Ok(ApiResponse {
            success: false,
            data: None,
            error: Some(err),
        });
    }

    let bind_host = resolve_bind_host(&host);
    let addr: SocketAddr = format!("{}:{}", bind_host, port)
        .parse()
        .map_err(|e| format!("Invalid address: {}", e))?;

    let ct = CancellationToken::new();
    let ct_clone = ct.clone();

    let config = build_http_config(port, ct_clone.clone());

    // Host and Origin allowlists. This is the whole reason for moving to rmcp 3:
    // 0.1.5's SSE server built its router internally and exposed no seam to add
    // either check, so a page the user visited could POST to loopback and invoke
    // tools.
    //
    // allowed_hosts defaults to loopback and closes DNS rebinding. allowed_origins
    // defaults to EMPTY, which DISABLES Origin validation entirely -- so it has to
    // be set explicitly. A Host check alone is not enough: a browser can fetch the
    // loopback endpoint with mode:'no-cors', the Host header matches, and only the
    // Origin reveals that the request came from another site.
    //
    // Listing just our own origins means a real MCP client (which sends no Origin
    // at all) still works, while anything originating in a browser tab is rejected
    // unless it is genuinely same-origin.

    // Bind BEFORE spawning. Binding inside the task left its error with nowhere
    // to go but eprintln!, while this function unconditionally reported success
    // and recorded a cancel token -- so an unusable port (already taken, or
    // privileged and EACCES) showed "Running" in the UI, and every retry was
    // refused with "already running" until the user pressed Stop.
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[MCP] Failed to bind {}: {}", addr, e);
            return Ok(ApiResponse {
                success: false,
                data: None,
                error: Some(format!("Could not listen on {}: {}", addr, e)),
            });
        }
    };

    let app_for_service = app.clone();
    tokio::spawn(async move {
        println!(
            "[MCP] Starting Streamable HTTP server on http://{}/mcp",
            addr
        );

        let service = StreamableHttpService::new(
            move || {
                Ok(ThinkProVantageHandler {
                    app: Some(app_for_service.clone()),
                })
            },
            Arc::new(LocalSessionManager::default()),
            config,
        );

        let router = axum::Router::new().nest_service(MCP_PATH, service);

        let server = axum::serve(listener, router).with_graceful_shutdown(async move {
            ct_clone.cancelled().await;
            println!("[MCP] Server stopped");
        });

        if let Err(e) = server.await {
            eprintln!("[MCP] Server error: {}", e);
        }
    });

    s.cancel_token = Some(ct);
    s.host = host.clone();
    s.port = port;

    println!("[MCP] Server started on {}:{}", host, port);
    Ok(ApiResponse {
        success: true,
        data: Some(format!(
            "MCP server running on http://{}:{}/mcp",
            host, port
        )),
        error: None,
    })
}

#[tauri::command]
pub async fn stop_mcp_server(
    state: tauri::State<'_, McpState>,
) -> Result<ApiResponse<String>, String> {
    let mut s = state.lock().await;

    if let Some(ct) = s.cancel_token.take() {
        ct.cancel();
        println!("[MCP] Server stopped");
        Ok(ApiResponse {
            success: true,
            data: Some("MCP server stopped".into()),
            error: None,
        })
    } else {
        Ok(ApiResponse {
            success: false,
            data: None,
            error: Some("MCP server is not running".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- Client-config endpoint --

    /// The UI and the docs tell users which URL to point their MCP client at.
    /// Both used to hardcode `/sse`, left over from rmcp 0.1.5's SSE transport,
    /// while rmcp 3 serves Streamable HTTP at `/mcp` and nothing at `/sse` — so
    /// every config copied out of the app 404'd on connect.
    ///
    /// The status payload now carries the path, and this pins that payload to
    /// the constant the router is built from.
    #[test]
    fn advertised_path_is_the_one_the_router_serves() {
        assert_eq!(MCP_PATH, "/mcp");
        assert!(
            MCP_PATH.starts_with('/'),
            "nest_service requires a leading slash"
        );
        assert_ne!(
            MCP_PATH, "/sse",
            "rmcp 3 removed the SSE server transport entirely"
        );
    }

    /// The source file must not reintroduce a second, hardcoded copy of the
    /// path. Scoped to code above the test module so this cannot match itself.
    #[test]
    fn router_path_is_not_hardcoded_alongside_the_constant() {
        let src = include_str!("mcp.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        assert!(
            !code.contains("nest_service(\""),
            "nest_service should be given MCP_PATH, not a literal"
        );
    }

    // -- Host and Origin allowlists (the point of the rmcp 3 migration) --

    /// Any port; the allowlists are built from whatever the server binds.
    const TEST_PORT: u16 = 8779;

    /// A browser sends `Host: 127.0.0.1:8779`, not a bare `127.0.0.1`, so the
    /// port-qualified forms must be listed or every real request is rejected.
    #[test]
    fn allowed_hosts_cover_the_port_qualified_forms() {
        let hosts = allowed_hosts(TEST_PORT);
        for expected in [
            "localhost".to_string(),
            format!("localhost:{}", TEST_PORT),
            "127.0.0.1".to_string(),
            format!("127.0.0.1:{}", TEST_PORT),
        ] {
            assert!(hosts.contains(&expected), "missing host {}", expected);
        }
    }

    /// Loopback only. A routable host here would reintroduce the exposure that
    /// validate_mcp_host already refuses at bind time.
    #[test]
    fn allowed_hosts_are_loopback_only() {
        for host in allowed_hosts(TEST_PORT) {
            let bare = host.split(':').next().unwrap_or(&host).to_string();
            assert!(
                bare == "localhost" || bare == "127.0.0.1" || bare == "::1",
                "{} is not a loopback host",
                host
            );
        }
    }

    /// rmcp leaves allowed_origins empty by default, and empty DISABLES Origin
    /// validation entirely. If this list is ever emptied, a page the user visits
    /// can reach the server on loopback again -- the Host header matches, because
    /// the request really is going to 127.0.0.1. Only the Origin gives it away.
    #[test]
    fn allowed_origins_is_never_empty() {
        assert!(
            !allowed_origins(TEST_PORT).is_empty(),
            "an empty allowed_origins turns Origin validation OFF"
        );
    }

    /// rmcp matches per RFC 6454 on (scheme, host, port), so a schemeless entry
    /// silently matches nothing.
    #[test]
    fn allowed_origins_carry_a_scheme_and_the_right_port() {
        for origin in allowed_origins(TEST_PORT) {
            assert!(origin.starts_with("http://"), "{} has no scheme", origin);
            assert!(
                origin.ends_with(&format!(":{}", TEST_PORT)),
                "{} does not name the server port",
                origin
            );
        }
    }

    /// The threat this closes: a page on another site fetching loopback.
    #[test]
    fn a_foreign_origin_is_not_allowed() {
        let origins = allowed_origins(TEST_PORT);
        for hostile in [
            "https://evil.example".to_string(),
            "http://evil.example".to_string(),
            "null".to_string(),
            format!("http://evil.example:{}", TEST_PORT),
        ] {
            assert!(
                !origins.contains(&hostile),
                "{} must not be allowed",
                hostile
            );
        }
    }

    // -- Fan speed validation --

    #[test]
    fn valid_fan_speeds_accepted() {
        for speed in VALID_FAN_SPEEDS {
            assert!(
                validate_fan_speed(speed).is_none(),
                "expected '{}' to be valid",
                speed
            );
        }
    }

    #[test]
    fn invalid_fan_speeds_rejected() {
        for speed in &["8", "-1", "turbo", "", "Auto", "FULL-SPEED"] {
            let err = validate_fan_speed(speed);
            assert!(err.is_some(), "expected '{}' to be invalid", speed);
            assert!(err.unwrap().contains(speed));
        }
    }

    // -- Battery threshold validation --

    #[test]
    fn valid_battery_thresholds() {
        assert!(validate_battery_thresholds(40, 80).is_none());
        assert!(validate_battery_thresholds(0, 100).is_none());
        assert!(validate_battery_thresholds(0, 1).is_none());
    }

    #[test]
    fn battery_start_must_be_less_than_stop() {
        assert_eq!(
            validate_battery_thresholds(80, 80).unwrap(),
            "Start must be less than stop"
        );
        assert_eq!(
            validate_battery_thresholds(90, 80).unwrap(),
            "Start must be less than stop"
        );
    }

    #[test]
    fn battery_stop_must_be_at_most_100() {
        assert_eq!(
            validate_battery_thresholds(50, 101).unwrap(),
            "Thresholds must be 0-100"
        );
    }

    // -- MCP host validation --

    #[test]
    fn valid_mcp_hosts() {
        assert!(validate_mcp_host("127.0.0.1").is_none());
        assert!(validate_mcp_host("localhost").is_none());
    }

    #[test]
    fn invalid_mcp_hosts_rejected() {
        for host in &["192.168.1.1", "10.0.0.1", "example.com", ""] {
            assert!(
                validate_mcp_host(host).is_some(),
                "expected '{}' to be rejected",
                host
            );
        }
    }

    /// The MCP server is unauthenticated and exposes fan/battery control, so it
    /// must never be bindable to a routable interface. Regression guard.
    #[test]
    fn wildcard_bind_is_rejected() {
        assert!(validate_mcp_host("0.0.0.0").is_some());
        assert!(validate_mcp_host("::").is_some());
    }

    // -- Bind host resolution --

    #[test]
    fn localhost_resolves_to_ip() {
        assert_eq!(resolve_bind_host("localhost"), "127.0.0.1");
    }

    #[test]
    fn ip_hosts_pass_through() {
        assert_eq!(resolve_bind_host("127.0.0.1"), "127.0.0.1");
        assert_eq!(resolve_bind_host("0.0.0.0"), "0.0.0.0");
    }

    // -- McpServerState defaults --

    #[test]
    fn default_state() {
        let state = McpServerState::default();
        assert_eq!(state.host, "127.0.0.1");
        assert_eq!(state.port, DEFAULT_MCP_PORT);
        assert!(state.cancel_token.is_none());
    }

    // -- ApiResponse serialization --

    #[test]
    fn api_response_success_serialization() {
        let resp = ApiResponse {
            success: true,
            data: Some("ok".to_string()),
            error: None,
        };
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["success"], true);
        assert_eq!(json["data"], "ok");
        assert!(json["error"].is_null());
    }

    #[test]
    fn api_response_error_serialization() {
        let resp: ApiResponse<String> = ApiResponse {
            success: false,
            data: None,
            error: Some("something broke".into()),
        };
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["success"], false);
        assert!(json["data"].is_null());
        assert_eq!(json["error"], "something broke");
    }

    #[test]
    fn gpu_source_validation_accepts_known_aliases_and_rejects_unknown() {
        assert_eq!(
            validate_gpu_source("ac").unwrap(),
            crate::settings::GpuPowerSource::Ac
        );
        assert_eq!(
            validate_gpu_source("PRF").unwrap(),
            crate::settings::GpuPowerSource::Ac
        );
        assert_eq!(
            validate_gpu_source("BAT").unwrap(),
            crate::settings::GpuPowerSource::Bat
        );
        assert_eq!(
            validate_gpu_source("bal").unwrap(),
            crate::settings::GpuPowerSource::Bat
        );
        assert_eq!(
            validate_gpu_source("SAV").unwrap(),
            crate::settings::GpuPowerSource::Sav
        );
        assert!(validate_gpu_source("auto").is_err());
    }

    #[test]
    fn fan_curve_validation_checks_bounds_duplicates_and_sorts() {
        let valid = validate_fan_curve_points(&[
            FanCurvePointInput { temp: 70, level: 5 },
            FanCurvePointInput { temp: 45, level: 1 },
        ])
        .unwrap();
        assert_eq!(valid.len(), 2);
        assert_eq!(valid[0].temp, 45);
        assert_eq!(valid[1].temp, 70);

        assert!(validate_fan_curve_points(&[]).is_err());
        assert!(validate_fan_curve_points(&[FanCurvePointInput { temp: 15, level: 1 }]).is_err());
        assert!(validate_fan_curve_points(&[FanCurvePointInput { temp: 50, level: 8 }]).is_err());
        assert!(validate_fan_curve_points(&[
            FanCurvePointInput { temp: 50, level: 1 },
            FanCurvePointInput { temp: 50, level: 2 },
        ])
        .is_err());
    }
}
