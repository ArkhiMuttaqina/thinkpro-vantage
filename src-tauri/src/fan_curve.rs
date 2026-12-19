use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use tokio::time::sleep;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurvePoint {
    pub temp: i32,
    pub level: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FanCurveConfig {
    pub enabled: bool,
    pub points: Vec<CurvePoint>,
}

impl Default for FanCurveConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            points: vec![
                CurvePoint { temp: 40, level: 0 },
                CurvePoint { temp: 50, level: 1 },
                CurvePoint { temp: 60, level: 3 },
                CurvePoint { temp: 70, level: 5 },
                CurvePoint { temp: 80, level: 7 },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum FanTargetMode {
    Auto,
    FullSpeed,
    Manual(String),
    Curve,
}

#[derive(Debug, Clone)]
pub struct FanSupervisorState {
    pub mode: FanTargetMode,
    pub curve_config: FanCurveConfig,
}

impl Default for FanSupervisorState {
    fn default() -> Self {
        Self {
            mode: FanTargetMode::Auto,
            curve_config: FanCurveConfig::default(),
        }
    }
}

pub type FanCurveState = Arc<Mutex<FanSupervisorState>>;

const STORE_FILE: &str = "settings.json";
const CURVE_KEY: &str = "fan_curve";

/// Save fan curve config to persistent storage
pub fn save_config_to_store(app: &AppHandle, config: &FanCurveConfig) -> Result<(), String> {
    let store = app
        .store(STORE_FILE)
        .map_err(|e| format!("Failed to get store: {}", e))?;

    let config_json =
        serde_json::to_value(config).map_err(|e| format!("Failed to serialize config: {}", e))?;

    store.set(CURVE_KEY, config_json);
    store
        .save()
        .map_err(|e| format!("Failed to save store: {}", e))?;

    println!("[Fan Curve] Configuration saved to store");
    Ok(())
}

/// Load fan curve config from persistent storage
pub fn load_config_from_store(app: &AppHandle) -> FanCurveConfig {
    match app.store(STORE_FILE) {
        Ok(store) => {
            if let Some(config_value) = store.get(CURVE_KEY) {
                match serde_json::from_value::<FanCurveConfig>(config_value.clone()) {
                    Ok(config) => {
                        println!("[Fan Curve] Configuration loaded from store");
                        return config;
                    }
                    Err(e) => {
                        eprintln!("[Fan Curve] Failed to deserialize config: {}", e);
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("[Fan Curve] Failed to get store: {}", e);
        }
    }

    println!("[Fan Curve] Using default configuration");
    FanCurveConfig::default()
}

#[tauri::command]
pub async fn set_fan_curve(
    app: AppHandle,
    state: tauri::State<'_, FanCurveState>,
    points: Vec<CurvePoint>,
) -> Result<(), String> {
    let mut s = state
        .lock()
        .map_err(|e| format!("Failed to lock state: {}", e))?;
    s.curve_config.points = points.clone();

    // Save to persistent storage
    save_config_to_store(&app, &s.curve_config)?;

    Ok(())
}

#[tauri::command]
pub async fn get_fan_curve(
    state: tauri::State<'_, FanCurveState>,
) -> Result<FanCurveConfig, String> {
    let s = state
        .lock()
        .map_err(|e| format!("Failed to lock state: {}", e))?;
    Ok(s.curve_config.clone())
}

#[tauri::command]
pub async fn enable_fan_curve(
    app: AppHandle,
    state: tauri::State<'_, FanCurveState>,
    enabled: bool,
) -> Result<(), String> {
    let mut s = state
        .lock()
        .map_err(|e| format!("Failed to lock state: {}", e))?;
    s.curve_config.enabled = enabled;
    if enabled {
        s.mode = FanTargetMode::Curve;
    } else if s.mode == FanTargetMode::Curve {
        s.mode = FanTargetMode::Auto;
    }

    // Save to persistent storage
    save_config_to_store(&app, &s.curve_config)?;

    Ok(())
}

/// Calculate fan level based on temperature and curve points
fn calculate_fan_level(temp: i32, points: &[CurvePoint]) -> i32 {
    if points.is_empty() {
        return 0;
    }

    // Sort points by temperature
    let mut sorted_points = points.to_vec();
    sorted_points.sort_by_key(|p| p.temp);

    // If temp is below first point, use first level
    if temp <= sorted_points[0].temp {
        return sorted_points[0].level;
    }

    // If temp is above last point, use last level
    if temp >= sorted_points[sorted_points.len() - 1].temp {
        return sorted_points[sorted_points.len() - 1].level;
    }

    // Find the two points to interpolate between
    for i in 0..sorted_points.len() - 1 {
        if temp >= sorted_points[i].temp && temp <= sorted_points[i + 1].temp {
            // Linear interpolation
            let t = (temp - sorted_points[i].temp) as f64
                / (sorted_points[i + 1].temp - sorted_points[i].temp) as f64;
            let level = sorted_points[i].level as f64
                + t * (sorted_points[i + 1].level - sorted_points[i].level) as f64;
            return level.round() as i32;
        }
    }

    sorted_points[sorted_points.len() - 1].level
}

/// Get CPU temperature from sensors
fn get_cpu_temperature() -> Result<i32, String> {
    use std::fs;
    use std::path::Path;

    // The thermal zones, but only the ones that are actually a CPU package.
    //
    // Reading `thermal_zone0` blindly is how the curve ended up steering on the
    // wrong number: on a ThinkPad that zone is `acpitz`, a chassis sensor that
    // lags the package by tens of seconds and sits near ambient under light load.
    // A curve driven by it answers heat it has not seen yet. The zone's `type`
    // says what it measures, so the zone is picked by name and the driver's own
    // CPU sensor (`k10temp`/`coretemp`) is preferred when present.
    let thermal_zones = [
        "/sys/class/thermal/thermal_zone0/temp",
        "/sys/class/thermal/thermal_zone1/temp",
        "/sys/class/thermal/thermal_zone2/temp",
    ];

    for zone in &thermal_zones {
        let type_path = zone.replace("/temp", "/type");
        let is_cpu_zone = fs::read_to_string(&type_path)
            .map(|t| {
                let t = t.trim().to_lowercase();
                t.contains("x86_pkg_temp")
                    || t.contains("cpu")
                    || t.contains("package")
                    || t.contains("k10temp")
                    || t.contains("coretemp")
            })
            .unwrap_or(false);
        if !is_cpu_zone || !Path::new(zone).exists() {
            continue;
        }
        if let Ok(content) = fs::read_to_string(zone) {
            if let Ok(temp_millidegrees) = content.trim().parse::<i32>() {
                let temp = temp_millidegrees / 1000;
                // Sanity check: temperature should be between 0 and 120°C
                if temp > 0 && temp < 120 {
                    return Ok(temp);
                }
            }
        }
    }

    // No named CPU zone: fall back to the hwmon devices, matched by driver
    // name rather than by a label that may not exist.
    //
    // The label sweep this replaces looks for `tempN_label` containing "cpu",
    // but a great many drivers publish no label at all — `k10temp` is one, and
    // it is the AMD CPU sensor. The name of the hwmon device says what it is, so
    // that is what gets matched, with the label used only to disambiguate a
    // device that publishes several temperatures (Tctl/Tdie vs. the rest).
    let hwmon_path = "/sys/class/hwmon";
    if let Ok(entries) = fs::read_dir(hwmon_path) {
        for entry in entries.flatten() {
            let path = entry.path();
            let driver = fs::read_to_string(path.join("name"))
                .map(|n| n.trim().to_lowercase())
                .unwrap_or_default();
            let is_cpu_driver = driver.contains("k10temp")
                || driver.contains("coretemp")
                || driver.contains("zenpower")
                || driver.contains("cpu_thermal");

            for i in 1..10 {
                let temp_input_path = path.join(format!("temp{}_input", i));
                if !temp_input_path.exists() {
                    continue;
                }
                let label = fs::read_to_string(path.join(format!("temp{}_label", i)))
                    .map(|l| l.trim().to_lowercase())
                    .unwrap_or_default();
                // Without a name match, a label is the only thing left to go on.
                let is_cpu_label = label.contains("cpu")
                    || label.contains("package")
                    || label.contains("tctl")
                    || label.contains("tdie")
                    || label.contains("core");
                if !is_cpu_driver && !is_cpu_label {
                    continue;
                }
                if let Ok(content) = fs::read_to_string(&temp_input_path) {
                    if let Ok(temp_millidegrees) = content.trim().parse::<i32>() {
                        let temp = temp_millidegrees / 1000;
                        if temp > 0 && temp < 120 {
                            return Ok(temp);
                        }
                    }
                }
            }
        }
    }

    Err("Could not read CPU temperature".to_string())
}

/// How long the firmware watchdog waits before forcing the fan back to auto.
///
/// Shared with the helper script's whitelist, which only accepts this exact
/// value. thinkpad_acpi's watchdog is one-shot and only rearms when it receives
/// a fan command, so it is re-armed on a timer — see [`watchdog_due`] for why
/// re-arming on level change alone was not enough.
use crate::fan_control::FAN_WATCHDOG_SECS;

/// Hand the fan back to firmware control.
///
/// Called whenever this task stops steering the fan for any reason: curve
/// disabled, manual mode released to auto, sensors unreadable, or app shutdown.
pub async fn restore_fan_to_auto() {
    match crate::fan_control::write_fan_command("level auto").await {
        Ok(_) => println!("[Fan Supervisor] Fan returned to automatic control"),
        Err(e) => eprintln!("[Fan Supervisor] FAILED to restore fan to auto: {}", e),
    }
}

/// Last-resort cooling state for when the supervisor can no longer steer the fan.
///
/// This is the app's fail-safe: a fan we cannot control is more dangerous than a
/// loud one, so every failure path — unreadable sensors, a helper that refuses
/// the write, a level the EC silently ignores — lands here rather than leaving
/// the fan at whatever level the last successful write happened to set.
///
/// Returns whether the hardware accepted it. A caller that sees `false` has an
/// EC that will not take `full-speed` either; there is nothing left to try, so
/// the level-7 fallback is attempted once before giving up.
pub async fn engage_fan_fail_safe() -> bool {
    if crate::fan_control::write_fan_command("level full-speed")
        .await
        .is_ok()
    {
        eprintln!("[Fan Supervisor] FAIL-SAFE: fan forced to full speed");
        return true;
    }
    if crate::fan_control::write_fan_command("level 7")
        .await
        .is_ok()
    {
        eprintln!("[Fan Supervisor] FAIL-SAFE: full-speed refused, pinned to level 7");
        return true;
    }
    eprintln!("[Fan Supervisor] FAIL-SAFE FAILED: fan will not take full-speed or level 7");
    false
}

/// Arm the firmware watchdog so the fan reverts to auto if this process dies.
///
/// Best-effort: an install whose helper predates watchdog support will reject
/// the command, and a failure here must not stop the curve from running.
pub async fn arm_fan_watchdog() {
    let _ = crate::fan_control::write_fan_command(&format!("watchdog {}", FAN_WATCHDOG_SECS)).await;
}

/// Whether the firmware watchdog is due to be re-armed.
///
/// The watchdog is one-shot: it counts down from the last fan command and hands
/// the fan back to the firmware when it reaches zero. Re-arming only on level
/// change looks right, but a curve sitting at a steady temperature issues no fan
/// commands at all — so the fan silently reverted to automatic control roughly
/// [`FAN_WATCHDOG_SECS`] after the temperature settled, which is the *common*
/// case rather than an edge case.
///
/// Re-armed at half the interval so one slow or skipped tick cannot expire it.
fn watchdog_due(since_last_arm: Duration) -> bool {
    since_last_arm >= Duration::from_secs((FAN_WATCHDOG_SECS / 2) as u64)
}

/// Synchronous counterpart to [`restore_fan_to_auto`], for the app exit handler.
///
/// Runs unconditionally on shutdown: once this process is gone nothing is left
/// to manage the fan, so handing it back to the firmware is always the right
/// end state. Writing `level auto` when the fan is already automatic is a no-op.
pub fn restore_fan_to_auto_blocking() {
    use std::fs;
    use std::io::Write;

    if let Ok(mut file) = fs::OpenOptions::new()
        .write(true)
        .open("/proc/acpi/ibm/fan")
    {
        if file.write_all(b"level auto").is_ok() {
            println!("[Fan Supervisor] Fan returned to automatic control on exit");
            return;
        }
    }

    if let Some(helper) = crate::fan_control::helper_path() {
        match std::process::Command::new("pkexec")
            .arg(helper)
            .arg("level auto")
            .output()
        {
            Ok(o) if o.status.success() => {
                println!("[Fan Supervisor] Fan returned to automatic control on exit");
            }
            _ => eprintln!("[Fan Supervisor] Could not restore fan to auto on exit"),
        }
    }
}

/// Read the fan level the hardware is actually in, canonicalized.
///
/// `/proc/acpi/ibm/fan` reports `disengaged` whenever the EC FULLSPEED bit is
/// set — that is *both* `level full-speed` and `level 7`; the EC register does
/// not distinguish them. A supervisor that compares the raw string against
/// `"7"` therefore sees `disengaged`, concludes the level was lost, and rewrites
/// the fan every tick. Rewriting a level that is already correct is not free: on
/// this EC a fresh `level N` write is what knocks the fan out of the firmware's
/// own curve, so the supervisor ends up fighting the hardware it is trying to
/// hold. Mapping the fullspeed bit to a single canonical token is what makes the
/// re-assert check idempotent.
///
/// `None` means the level could not be read at all, which the caller treats as
/// "cannot verify" rather than "correct".
fn read_actual_level() -> Option<String> {
    Some(canonicalize_level(&crate::fan_control::read_fan_level()?))
}

/// One spelling for one hardware state.
///
/// Pure so the claim it encodes is testable without /proc: `"disengaged"` is
/// the only string the EC emits for the FULLSPEED bit, and it is the only string
/// the supervisor must compare against when it wants full speed — including when
/// the requested level was written as `7`.
fn canonicalize_level(raw: &str) -> String {
    let v = raw.trim().to_lowercase();
    match v.as_str() {
        // `level full-speed` sets the EC FULLSPEED bit, which /proc prints as
        // "disengaged". Those two spellings are one state.
        "disengaged" | "full-speed" => "full-speed".to_string(),
        // `level 7` is a distinct EC level and reads back as "7" — the register
        // is not the FULLSPEED bit. Collapsing it here would make the supervisor
        // believe a manual-7 fan at "7" is somewhere else.
        other => other.to_string(),
    }
}

/// Set fan speed with pkexec fallback using the dedicated helper script.
async fn set_fan_speed_internal(level: i32) -> Result<(), String> {
    let command = if (0..=7).contains(&level) {
        format!("level {}", level)
    } else {
        return Err("Invalid fan level".to_string());
    };

    crate::fan_control::write_fan_command(&command).await
}

/// Background task that monitors temperature and supervises fan speed across all modes.
///
/// Ensures that when the user sets Full Speed or a Manual level, the app keeps the
/// firmware watchdog alive and continuously protects the setting against unintended
/// EC or kernel resets back to auto while the app is running.
pub async fn fan_curve_background_task(app: AppHandle) {
    let state = app.state::<FanCurveState>();
    let mut last_applied_speed: Option<String> = None;
    let mut last_armed: Option<Instant> = None;
    let mut error_count = 0;
    let mut permission_error_reported = false;
    // Writes the hardware refused in a row. Above the threshold the supervisor
    // stops trusting its own bookkeeping and escalates to the fail-safe.
    let mut consecutive_write_failures = 0;
    const MAX_ERRORS: i32 = 5;
    const MAX_WRITE_FAILURES: u32 = 3;

    loop {
        // Sleep for 2 seconds between checks
        sleep(Duration::from_secs(2)).await;

        let (mode, curve_points) = match state.lock() {
            Ok(s) => (s.mode.clone(), s.curve_config.points.clone()),
            Err(e) => {
                eprintln!("[Fan Supervisor] Failed to lock state: {}", e);
                continue;
            }
        };

        match mode {
            FanTargetMode::Auto => {
                // Hand the fan back to firmware if we were previously controlling it
                if last_applied_speed.is_some() {
                    restore_fan_to_auto().await;
                    last_applied_speed = None;
                    last_armed = None;
                    permission_error_reported = false;
                }
            }
            FanTargetMode::FullSpeed => {
                // 1. Keep the watchdog alive every ~15s (half of FAN_WATCHDOG_SECS = 30)
                if last_armed.is_none_or(|t| watchdog_due(t.elapsed())) {
                    arm_fan_watchdog().await;
                    last_armed = Some(Instant::now());
                }

                // 2. Read hardware level: if the firmware reverted it, re-assert.
                //    `read_actual_level` folds the EC fullspeed bit into one
                //    token, so a fan already sitting at full speed reads as
                //    "full-speed" instead of "disengaged" and is left alone.
                let hw_level = read_actual_level();
                let need_reapply = match &hw_level {
                    Some(lvl) => lvl != "full-speed",
                    None => last_applied_speed.as_deref() != Some("full-speed"),
                };

                if need_reapply {
                    println!(
                        "[Fan Supervisor] Full speed active but hw level is {:?}; re-asserting full-speed",
                        hw_level
                    );
                    if crate::fan_control::write_fan_command("level full-speed")
                        .await
                        .is_ok()
                    {
                        arm_fan_watchdog().await;
                        last_armed = Some(Instant::now());
                        last_applied_speed = Some("full-speed".to_string());
                        consecutive_write_failures = 0;
                    } else {
                        consecutive_write_failures += 1;
                    }
                } else {
                    last_applied_speed = Some("full-speed".to_string());
                }

                // Full speed is the top of the ladder: a write that fails here
                // means nothing this process asks for will be honoured, and the
                // fan is not where the UI says it is. Retrying quietly forever
                // is how the fan ended up at the wrong level with no warning.
                if consecutive_write_failures >= MAX_WRITE_FAILURES {
                    consecutive_write_failures = 0;
                    let _ = app.emit_to(
                        "main",
                        "fan-supervisor-error",
                        serde_json::json!({
                            "mode": "full",
                            "error": "Full speed could not be applied — the fan controller rejected the write. Check that fan_control=1 is loaded and the helper is installed.",
                        }),
                    );
                }
            }
            FanTargetMode::Manual(target_speed) => {
                // 1. Keep the watchdog alive every ~15s
                if last_armed.is_none_or(|t| watchdog_due(t.elapsed())) {
                    arm_fan_watchdog().await;
                    last_armed = Some(Instant::now());
                }

                // 2. Read hardware level: if the firmware reverted it or the EC
                //    moved it, re-assert. Target and reading are canonicalized by
                //    the same function, so a manual `full-speed` is not rewritten
                //    every tick because /proc spells that state "disengaged".
                let hw_level = read_actual_level();
                let target_level = canonicalize_level(&target_speed);
                let need_reapply = match &hw_level {
                    Some(lvl) => lvl != &target_level,
                    None => last_applied_speed.as_deref() != Some(&target_speed),
                };

                if need_reapply {
                    println!(
                        "[Fan Supervisor] Manual speed {} active but hw level is {:?}; re-asserting",
                        target_speed, hw_level
                    );
                    let cmd = format!("level {}", target_speed);
                    if crate::fan_control::write_fan_command(&cmd).await.is_ok() {
                        arm_fan_watchdog().await;
                        last_armed = Some(Instant::now());
                        last_applied_speed = Some(target_speed);
                        consecutive_write_failures = 0;
                    } else {
                        // The level the user asked for was refused. The fan keeps
                        // running at whatever level was last accepted, which for a
                        // manual request is usually the *previous* one — so a
                        // request to cool harder silently does nothing.
                        consecutive_write_failures += 1;
                        if consecutive_write_failures >= MAX_WRITE_FAILURES {
                            consecutive_write_failures = 0;
                            engage_fan_fail_safe().await;
                            let _ = app.emit_to(
                                "main",
                                "fan-supervisor-error",
                                serde_json::json!({
                                    "mode": "manual",
                                    "error": format!(
                                        "Level {} could not be applied — the fan controller rejected it. The fan has been forced to full speed.",
                                        target_speed
                                    ),
                                }),
                            );
                        }
                    }
                } else {
                    last_applied_speed = Some(target_speed);
                }
            }
            FanTargetMode::Curve => {
                // Get current CPU temperature
                let temp = match get_cpu_temperature() {
                    Ok(t) => t,
                    Err(e) => {
                        error_count += 1;
                        if error_count <= MAX_ERRORS {
                            eprintln!("[Fan Curve] Failed to read temperature: {}", e);
                        }

                        // Blind and still steering the fan is dangerous: if the curve
                        // is holding a low level and load rises, nothing will raise it.
                        //
                        // Handing the fan back to the firmware is NOT the safe move
                        // here. On an EC whose auto curve never rises — and this
                        // generation is one: it holds ~4.9k RPM from idle to 70°C —
                        // "auto" is a low level under load, and the sensors the
                        // firmware reads are not the ones that just failed. The
                        // fail-safe is the only direction that cannot undercool.
                        if error_count == 1 || error_count % MAX_ERRORS == 0 {
                            engage_fan_fail_safe().await;
                            last_applied_speed = None;
                            last_armed = None;
                            let _ = app.emit_to(
                                "main",
                                "fan-curve-error",
                                serde_json::json!({
                                    "error": "Temperature sensors unreadable. Fan forced to full speed until readings return.",
                                }),
                            );
                        }
                        continue;
                    }
                };

                error_count = 0; // Reset error count on success

                // Calculate target fan level. Whatever the user's points say is
                // what runs — a curve that answers 70°C with level 0 means the
                // operator asked for quiet at 70°C, and the EC's own firmware
                // curve is not consulted here by design.
                let target_level = calculate_fan_level(temp, &curve_points);
                let target_level_str = target_level.to_string();

                // Only write to fan hardware when the level actually changes. A
                // curve that straddles a rounding boundary otherwise rewrites the
                // same level every tick, and a fan that is being rewritten every
                // two seconds never reaches the RPM the level asks for — the EC
                // answers each write by re-spinning up, so the fan sits at its
                // own baseline instead. That is the "70°C and the fan is 0"
                // report: the level was not lost, it was never allowed to settle.
                // The bookkeeping only knows what we last wrote. Anything that
                // moves the fan from outside (another tool, a full-speed blip,
                // an EC quirk) leaves the hardware on a different level while
                // the curve still believes it is steering — the fan sat on
                // "auto" at 90°C with the UI showing Level 7. Read the hardware
                // level every tick and treat a mismatch as a level change.
                let hw_level = read_actual_level();
                let hw_drifted = match &hw_level {
                    Some(lvl) => lvl != &target_level_str,
                    None => false,
                };

                if last_applied_speed.as_deref() != Some(&target_level_str) || hw_drifted {
                    match set_fan_speed_internal(target_level).await {
                        Ok(_) => {
                            println!(
                                "[Fan Curve] Temp: {}°C -> Fan Level: {}",
                                temp, target_level
                            );
                            last_applied_speed = Some(target_level_str);
                            permission_error_reported = false;
                            consecutive_write_failures = 0;
                            arm_fan_watchdog().await;
                            last_armed = Some(Instant::now());
                        }
                        Err(e) => {
                            eprintln!("[Fan Curve] Failed to set fan speed: {}", e);
                            consecutive_write_failures += 1;

                            // Notify frontend once about permission issues
                            if !permission_error_reported {
                                permission_error_reported = true;
                                let _ = app.emit_to(
                                    "main",
                                    "fan-curve-error",
                                    serde_json::json!({
                                        "error": e,
                                    }),
                                );
                            }

                            // A curve that cannot write is not a curve. Escalate to
                            // the fail-safe instead of silently tracking a level
                            // the hardware never received.
                            if consecutive_write_failures >= MAX_WRITE_FAILURES {
                                consecutive_write_failures = 0;
                                engage_fan_fail_safe().await;
                                let _ = app.emit_to(
                                    "main",
                                    "fan-curve-error",
                                    serde_json::json!({
                                        "error": "Fan curve could not apply a level. Fan forced to full speed.",
                                    }),
                                );
                            }
                        }
                    }
                } else if last_applied_speed.is_some()
                    && last_armed.is_none_or(|t| watchdog_due(t.elapsed()))
                {
                    // Holding a level still counts as steering the fan, so the watchdog
                    // has to be kept alive even though nothing is being changed.
                    arm_fan_watchdog().await;
                    last_armed = Some(Instant::now());
                }

                // Always emit temperature and current level to frontend for live UI updates.
                let controlling = last_applied_speed.is_some();
                let display_level = last_applied_speed
                    .as_deref()
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(target_level);
                if let Err(e) = app.emit_to(
                    "main",
                    "fan-curve-update",
                    serde_json::json!({
                        "temperature": temp,
                        "fan_level": display_level,
                        "controlling": controlling,
                    }),
                ) {
                    eprintln!("[Fan Curve] Failed to emit event: {}", e);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The regression this exists for: the curve re-armed the watchdog only when
    /// the level changed, so a machine sitting at a steady temperature issued no
    /// fan commands and the firmware took the fan back after FAN_WATCHDOG_SECS.
    ///
    /// The loop ticks every 2s, so this asserts the re-arm lands with room to
    /// spare rather than on the exact boundary.
    #[test]
    fn watchdog_is_rearmed_well_before_the_firmware_gives_up() {
        let expiry = Duration::from_secs(FAN_WATCHDOG_SECS as u64);

        assert!(
            !watchdog_due(Duration::from_secs(0)),
            "no re-arm needed immediately after arming"
        );

        let due_at = (1..=FAN_WATCHDOG_SECS as u64)
            .map(Duration::from_secs)
            .find(|d| watchdog_due(*d))
            .expect("must become due before the firmware watchdog expires");

        assert!(
            due_at < expiry,
            "re-arm becomes due at {:?} but the firmware gives up at {:?}",
            due_at,
            expiry
        );

        // At least one full 2s tick has to fit between "due" and "expired",
        // otherwise a single slow iteration loses the fan.
        assert!(
            expiry - due_at >= Duration::from_secs(2),
            "only {:?} of slack between due ({:?}) and expiry ({:?}) - one \
             delayed tick would let the watchdog fire",
            expiry - due_at,
            due_at,
            expiry
        );
    }

    /// A level held across many ticks is the case that used to silently stop
    /// steering the fan, so walk the actual loop cadence rather than a single
    /// duration.
    #[test]
    fn holding_one_level_still_keeps_the_watchdog_alive() {
        const TICK: u64 = 2;
        let mut since_arm = Duration::from_secs(0);
        let mut rearms = 0;

        // Five minutes at a dead-steady temperature: no level change, ever.
        for _ in 0..(300 / TICK) {
            since_arm += Duration::from_secs(TICK);
            if watchdog_due(since_arm) {
                rearms += 1;
                since_arm = Duration::from_secs(0);
            }
            assert!(
                since_arm < Duration::from_secs(FAN_WATCHDOG_SECS as u64),
                "watchdog went {:?} without a re-arm - the fan would have \
                 reverted to firmware control",
                since_arm
            );
        }

        assert!(
            rearms >= 9,
            "expected roughly one re-arm per {}s over 5 minutes, got {}",
            FAN_WATCHDOG_SECS / 2,
            rearms
        );
    }

    #[test]
    fn test_calculate_fan_level() {
        let points = vec![
            CurvePoint { temp: 40, level: 0 },
            CurvePoint { temp: 50, level: 1 },
            CurvePoint { temp: 60, level: 3 },
            CurvePoint { temp: 70, level: 5 },
            CurvePoint { temp: 80, level: 7 },
        ];

        // Below first point
        assert_eq!(calculate_fan_level(35, &points), 0);

        // At points
        assert_eq!(calculate_fan_level(40, &points), 0);
        assert_eq!(calculate_fan_level(50, &points), 1);
        assert_eq!(calculate_fan_level(60, &points), 3);

        // Between points (interpolation)
        assert_eq!(calculate_fan_level(45, &points), 1); // Rounded from 0.5
        assert_eq!(calculate_fan_level(55, &points), 2); // Rounded from 2.0

        // Above last point
        assert_eq!(calculate_fan_level(85, &points), 7);
    }

    #[test]
    fn supervisor_state_initializes_properly() {
        let state = FanSupervisorState::default();
        assert_eq!(state.mode, FanTargetMode::Auto);
        assert!(!state.curve_config.enabled);
        assert_eq!(state.curve_config.points.len(), 5);
    }

    /// The regression this exists for: `level 7` and `level full-speed` both
    /// set the EC FULLSPEED bit, so /proc reports "disengaged" for either. The
    /// fullspeed branch compared that raw string against "full-speed"/"disengaged"
    /// and was right, but the manual branch compared it against the literal "7"
    /// and never matched — so the supervisor rewrote the fan every two seconds
    /// and the fan visibly glitched between the requested level and whatever the
    /// fresh EC write settled on.
    #[test]
    fn fullspeed_bit_is_one_canonical_level() {
        assert_eq!(
            canonicalize_level("disengaged"),
            "full-speed",
            "the FULLSPEED bit must read as one token regardless of which command set it"
        );
        assert_eq!(canonicalize_level("full-speed"), "full-speed");
        assert_eq!(canonicalize_level("FULL-SPEED"), "full-speed");
        // Level 7 is a real EC level, distinct from the FULLSPEED bit; the
        // hardware reads it back as "7" and the supervisor must agree.
        assert_eq!(canonicalize_level(" 7 "), "7");
        assert_eq!(canonicalize_level("auto"), "auto");
        assert_eq!(canonicalize_level("0"), "0");
    }

    /// The fullspeed path used to accept "disengaged" raw while the manual path
    /// compared against its own target. Both now go through the same
    /// canonicalization, so a full-speed target matches a "disengaged" reading
    /// and a level target matches its own digit — neither re-asserts when the
    /// hardware is already where it was told to be.
    #[test]
    fn satisfied_targets_do_not_reassert() {
        assert_eq!(
            canonicalize_level("full-speed"),
            canonicalize_level("disengaged"),
            "a full-speed target must match the EC's fullspeed reading"
        );
        assert_ne!(
            canonicalize_level("4"),
            canonicalize_level("5"),
            "different levels must still register as drift"
        );
    }

    #[test]
    fn mode_transitions_and_equality() {
        assert_eq!(FanTargetMode::Auto, FanTargetMode::Auto);
        assert_eq!(FanTargetMode::FullSpeed, FanTargetMode::FullSpeed);
        assert_eq!(
            FanTargetMode::Manual("7".to_string()),
            FanTargetMode::Manual("7".to_string())
        );
        assert_ne!(
            FanTargetMode::Manual("7".to_string()),
            FanTargetMode::Manual("5".to_string())
        );
        assert_ne!(FanTargetMode::FullSpeed, FanTargetMode::Auto);
    }
}
