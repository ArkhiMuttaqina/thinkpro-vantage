// Settings & Backup View
import { showStatus } from '../utils.js';
import { applyAllSettings } from '../settingsManager.js';
import { toast, runWithState, errorText } from '../ui.js';

const invoke = (...args) => window.__TAURI__?.core?.invoke(...args);
const getAppVersion = () => window.__TAURI__?.app?.getVersion?.();

let statusTimeout = null;
let gnomeStatusTimeout = null;
let updatesStatusTimeout = null;
let currentGnomeStatus = null;
let cachedUpdateInfo = null;
let cachedConfigReport = null;

export function setupSettingsHandlers() {
  const btnExport = document.getElementById('btn-export-settings');
  const btnImport = document.getElementById('btn-import-settings');
  const btnReset = document.getElementById('btn-reset-settings');
  const fileInput = document.getElementById('input-import-settings');

  if (btnExport) {
    btnExport.addEventListener('click', handleExportSettings);
  }

  if (btnImport && fileInput) {
    btnImport.addEventListener('click', () => {
      fileInput.click();
    });

    fileInput.addEventListener('change', handleImportFileSelected);
  }

  if (btnReset) {
    btnReset.addEventListener('click', handleResetSettings);
  }

  const btnToggleAutostart = document.getElementById('btn-toggle-autostart');
  if (btnToggleAutostart) {
    btnToggleAutostart.addEventListener('click', handleToggleAutostart);
  }

  setupGnomeExtensionHandlers();
  setupUpdaterHandlers();
}

function setupUpdaterHandlers() {
  const bindPrefToggle = (id, settingKey) => {
    const el = document.getElementById(id);
    if (!el) {
      return;
    }
    el.addEventListener('change', async () => {
      try {
        await invoke('update_setting', { key: settingKey, value: el.checked });
        showUpdatesBanner('Update preference saved.', 'success');
      } catch (error) {
        el.checked = !el.checked;
        showUpdatesBanner(`Could not save preference: ${errorText(error)}`, 'error');
      }
    });
  };

  bindPrefToggle('toggle-auto-check-updates', 'auto_check_updates');
  bindPrefToggle('toggle-auto-install-updates', 'auto_install_updates');
  bindPrefToggle('toggle-auto-resolve-config', 'auto_resolve_config');

  const btnCheck = document.getElementById('btn-check-updates');
  if (btnCheck) {
    btnCheck.addEventListener('click', () => handleCheckForUpdates(btnCheck));
  }

  const btnInstall = document.getElementById('btn-install-update');
  if (btnInstall) {
    btnInstall.addEventListener('click', () => handleInstallUpdate(btnInstall));
  }

  const btnResolve = document.getElementById('btn-resolve-config');
  if (btnResolve) {
    btnResolve.addEventListener('click', () => handleResolveConfigs(btnResolve, true));
  }
}

function setupGnomeExtensionHandlers() {
  const btnToggle = document.getElementById('btn-toggle-gnome-ext');
  const btnReinstall = document.getElementById('btn-reinstall-gnome-ext');
  const btnUninstall = document.getElementById('btn-uninstall-gnome-ext');

  if (btnToggle) {
    btnToggle.addEventListener('click', handleToggleGnomeExtension);
  }

  if (btnReinstall) {
    btnReinstall.addEventListener('click', handleReinstallGnomeExtension);
  }

  if (btnUninstall) {
    btnUninstall.addEventListener('click', handleUninstallGnomeExtension);
  }
}

/**
 * Load settings view data and display current configurations
 */
export async function loadSettingsView() {
  try {
    const settings = await invoke('load_app_settings');
    updateSettingsDisplay(settings);
    updateUpdaterPreferencesDisplay(settings);
  } catch (error) {
    console.error('[Settings View] Failed to load settings:', error);
  }

  await mountInstalledVersion();
  renderUpdateCheckResult(cachedUpdateInfo);
  await handleResolveConfigs(null, false);
  await refreshAutostartDisplay();
  await loadGnomeExtensionStatus();
}

/**
 * Paint the Auto Start row from the login entry on disk rather than from the
 * saved boolean. The two can drift (a hand-deleted entry, another tool writing
 * one), and the row must show what is actually there.
 */
async function refreshAutostartDisplay() {
  try {
    const status = await invoke('get_autostart_status');
    renderAutostartStatus(status);
    return status;
  } catch (error) {
    console.error('[Settings] Failed to read autostart status:', error);
    return null;
  }
}

function renderAutostartStatus(status) {
  if (!status) {
    return;
  }
  setText('cfg-autostart', status.enabled ? 'Enabled' : 'Disabled');
  const btn = document.getElementById('btn-toggle-autostart');
  if (btn) {
    btn.textContent = status.enabled ? 'Turn Off' : 'Turn On';
    btn.disabled = false;
  }
}

async function handleToggleAutostart() {
  const btn = document.getElementById('btn-toggle-autostart');
  if (btn) {
    btn.disabled = true;
  }

  try {
    // Read the current state instead of trusting a cached boolean, then ask for
    // the opposite; the backend writes or removes the entry and answers with
    // the state it left behind.
    const current = await invoke('get_autostart_status');
    const status = await invoke('set_autostart', { enabled: !current.enabled });
    renderAutostartStatus(status);
    showStatus(
      status.enabled ? '✓ Auto start enabled' : 'Auto start disabled',
      status.enabled ? 'success' : 'info'
    );
  } catch (error) {
    console.error('[Settings] Failed to toggle autostart:', error);
    showStatus('Failed to change auto start', 'error');
    await refreshAutostartDisplay();
  } finally {
    if (btn) {
      btn.disabled = false;
    }
  }
}

export async function loadGnomeExtensionStatus() {
  try {
    const status = await invoke('get_gnome_extension_status');
    currentGnomeStatus = status;
    updateGnomeExtensionDisplay(status);
  } catch (error) {
    console.error('[Settings View] Failed to load GNOME extension status:', error);
  }
}

function updateGnomeExtensionDisplay(status) {
  if (!status) {
    return;
  }

  const badgeEl = document.getElementById('gnome-ext-badge');
  const desktopEl = document.getElementById('gnome-ext-desktop');
  const statusTextEl = document.getElementById('gnome-ext-status-text');
  const pathEl = document.getElementById('gnome-ext-path');
  const restartNoticeEl = document.getElementById('gnome-ext-restart-notice');
  const btnToggleTextEl = document.getElementById('btn-toggle-gnome-ext-text');
  const btnToggleEl = document.getElementById('btn-toggle-gnome-ext');
  const cfgGnomeEl = document.getElementById('cfg-gnome-extension');

  // Desktop environment label
  if (desktopEl) {
    if (status.is_gnome) {
      desktopEl.textContent = status.shell_version
        ? `GNOME Shell ${status.shell_version}`
        : 'GNOME Shell';
    } else {
      desktopEl.textContent = 'Non-GNOME Desktop';
    }
  }

  // Installation Path
  if (pathEl && status.install_path) {
    pathEl.textContent = status.install_path;
  }

  // Status Badge and text
  if (badgeEl && statusTextEl) {
    badgeEl.className = 'extension-badge';

    if (!status.is_gnome) {
      badgeEl.classList.add('badge-neutral');
      badgeEl.textContent = 'Unsupported Desktop';
      statusTextEl.textContent = 'GNOME Desktop not detected';
    } else if (status.is_active) {
      badgeEl.classList.add('badge-success');
      badgeEl.textContent = 'Active';
      statusTextEl.textContent = 'Active in GNOME top panel';
    } else if (status.needs_restart) {
      badgeEl.classList.add('badge-warning');
      badgeEl.textContent = 'Restart Needed';
      statusTextEl.textContent = 'Enabled (Re-login required on Wayland)';
    } else if (status.is_enabled) {
      badgeEl.classList.add('badge-success');
      badgeEl.textContent = 'Enabled';
      statusTextEl.textContent = 'Enabled in GNOME Shell';
    } else if (status.is_installed) {
      badgeEl.classList.add('badge-neutral');
      badgeEl.textContent = 'Disabled';
      statusTextEl.textContent = 'Installed (Disabled)';
    } else {
      badgeEl.classList.add('badge-neutral');
      badgeEl.textContent = 'Not Installed';
      statusTextEl.textContent = 'Not installed';
    }
  }

  // Session restart reminder banner
  if (restartNoticeEl) {
    restartNoticeEl.style.display = status.needs_restart ? 'flex' : 'none';
  }

  // Toggle button state
  if (btnToggleTextEl && btnToggleEl) {
    if (status.is_enabled) {
      btnToggleTextEl.textContent = 'Disable Indicator';
      btnToggleEl.className = 'btn-secondary';
    } else {
      btnToggleTextEl.textContent = status.is_installed ? 'Enable Indicator' : 'Install & Enable';
      btnToggleEl.className = 'btn-primary';
    }
  }

  // Active configuration overview item
  if (cfgGnomeEl) {
    if (status.is_active) {
      cfgGnomeEl.textContent = 'Active';
    } else if (status.is_enabled) {
      cfgGnomeEl.textContent = 'Enabled';
    } else if (status.is_installed) {
      cfgGnomeEl.textContent = 'Disabled';
    } else {
      cfgGnomeEl.textContent = 'Not Installed';
    }
  }
}

async function handleToggleGnomeExtension() {
  const shouldEnable = !currentGnomeStatus || !currentGnomeStatus.is_enabled;
  try {
    showGnomeExtBanner(
      shouldEnable ? 'Enabling GNOME indicator...' : 'Disabling GNOME indicator...',
      'info'
    );
    const updated = await invoke('enable_gnome_extension', { enable: shouldEnable });
    currentGnomeStatus = updated;
    updateGnomeExtensionDisplay(updated);

    if (shouldEnable) {
      const msg = updated.needs_restart
        ? '✓ Extension enabled! Please log out and back in to view it in the top bar.'
        : '✓ Extension enabled successfully!';
      showGnomeExtBanner(msg, 'success');
      showStatus('✓ Top panel indicator enabled', 'success');
    } else {
      showGnomeExtBanner('✓ Extension disabled', 'info');
      showStatus('Top panel indicator disabled', 'info');
    }
  } catch (error) {
    console.error('[Settings] Toggle GNOME extension failed:', error);
    showGnomeExtBanner(`Failed to change extension state: ${error}`, 'error');
    showStatus('Operation failed', 'error');
  }
}

async function handleReinstallGnomeExtension() {
  try {
    showGnomeExtBanner('Reinstalling extension files...', 'info');
    const updated = await invoke('install_gnome_extension');
    currentGnomeStatus = updated;
    updateGnomeExtensionDisplay(updated);

    showGnomeExtBanner('✓ Extension files reinstalled and updated successfully!', 'success');
    showStatus('✓ Extension files updated', 'success');
  } catch (error) {
    console.error('[Settings] Reinstall GNOME extension failed:', error);
    showGnomeExtBanner(`Failed to reinstall extension: ${error}`, 'error');
    showStatus('Reinstall failed', 'error');
  }
}

async function handleUninstallGnomeExtension() {
  const confirmed = confirm(
    'Are you sure you want to uninstall the ThinkPro Vantage GNOME top bar indicator extension?\n\nThis will remove the extension files from your user directory.'
  );

  if (!confirmed) {
    return;
  }

  try {
    showGnomeExtBanner('Uninstalling extension...', 'info');
    const updated = await invoke('uninstall_gnome_extension');
    currentGnomeStatus = updated;
    updateGnomeExtensionDisplay(updated);

    showGnomeExtBanner('✓ Extension uninstalled from user directory', 'success');
    showStatus('Extension uninstalled', 'info');
  } catch (error) {
    console.error('[Settings] Uninstall GNOME extension failed:', error);
    showGnomeExtBanner(`Failed to uninstall extension: ${error}`, 'error');
    showStatus('Uninstall failed', 'error');
  }
}

function showGnomeExtBanner(message, type = 'info') {
  const banner = document.getElementById('gnome-ext-action-message');
  if (!banner) {
    return;
  }

  if (gnomeStatusTimeout) {
    clearTimeout(gnomeStatusTimeout);
  }

  banner.textContent = message;
  banner.className = `settings-status-banner ${type}`;
  banner.style.display = 'block';

  if (type === 'success' || type === 'info') {
    gnomeStatusTimeout = setTimeout(() => {
      banner.style.display = 'none';
    }, 6000);
  }
}

async function handleExportSettings() {
  try {
    showSettingsBanner('Preparing settings export...', 'info');
    const jsonString = await invoke('export_settings');

    // Trigger browser/webview file download
    const blob = new Blob([jsonString], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    const dateStr = new Date().toISOString().slice(0, 10);
    a.href = url;
    a.download = `thinkpro-vantage-settings-${dateStr}.json`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);

    // Refresh display to show the synchronized exported settings
    const activeSettings = await invoke('load_app_settings');
    updateSettingsDisplay(activeSettings);

    showSettingsBanner('✓ Settings exported successfully to JSON file', 'success');
    showStatus('✓ Settings exported', 'success');
  } catch (error) {
    console.error('[Settings] Export failed:', error);
    showSettingsBanner(`Failed to export settings: ${error}`, 'error');
    showStatus('Export failed', 'error');
  }
}

async function handleImportFileSelected(event) {
  const file = event.target.files && event.target.files[0];
  if (!file) {
    return;
  }

  try {
    showSettingsBanner('Reading backup file...', 'info');
    const text = await file.text();

    const imported = await invoke('import_settings', { jsonContent: text });
    console.log('[Settings] Imported settings:', imported);

    // Apply the imported settings across the system, hardware, and active views
    await applyAllSettings(imported, true);

    // Refresh UI display. The backend reconciled the login entry to the
    // imported intent, so read it back rather than assuming.
    updateSettingsDisplay(imported);
    await refreshAutostartDisplay();

    showSettingsBanner('✓ Settings successfully imported and applied to hardware!', 'success');
    showStatus('✓ Settings imported & applied', 'success');
  } catch (error) {
    console.error('[Settings] Import failed:', error);
    showSettingsBanner(`Import failed: ${error}`, 'error');
    showStatus('Import failed', 'error');
  } finally {
    // Reset file input so re-selecting the same file fires change event
    event.target.value = '';
  }
}

async function handleResetSettings() {
  const confirmed = confirm(
    'Are you sure you want to reset all settings to default values?\n\nThis will restore factory defaults for fan control, battery thresholds, and performance profiles.'
  );

  if (!confirmed) {
    return;
  }

  try {
    showSettingsBanner('Resetting settings to defaults...', 'info');
    const defaults = await invoke('reset_settings');
    await applyAllSettings(defaults, true);
    updateSettingsDisplay(defaults);
    await refreshAutostartDisplay();

    showSettingsBanner('✓ Settings have been reset to factory defaults', 'success');
    showStatus('✓ Reset to defaults', 'success');
  } catch (error) {
    console.error('[Settings] Reset failed:', error);
    showSettingsBanner(`Failed to reset settings: ${error}`, 'error');
    showStatus('Reset failed', 'error');
  }
}

function updateSettingsDisplay(settings) {
  if (!settings) {
    return;
  }

  setText('cfg-fan-mode', settings.fan_mode);
  setText('cfg-fan-level', settings.fan_level);
  setText(
    'cfg-fan-curve',
    settings.fan_curve_enabled
      ? `Enabled (${settings.fan_curve_points ? settings.fan_curve_points.length : 0} pts)`
      : 'Disabled'
  );

  setText('cfg-battery-start', `${settings.battery_start_threshold}%`);
  setText('cfg-battery-stop', `${settings.battery_stop_threshold}%`);

  setText('cfg-cpu-governor', settings.cpu_governor || 'default');
  setText('cfg-turbo-boost', settings.turbo_boost_enabled ? 'Enabled' : 'Disabled');
  setText('cfg-power-profile', settings.power_profile || 'default');

  setText('cfg-theme', settings.theme || 'system');
  // cfg-autostart is deliberately not set here: it is painted from the login
  // entry on disk by refreshAutostartDisplay(), so it can never show a state
  // the entry does not have.
  setText('cfg-minimize-tray', settings.minimize_to_tray ? 'Enabled' : 'Disabled');
}

function setText(id, value) {
  const el = document.getElementById(id);
  if (el) {
    el.textContent = value !== undefined && value !== null ? String(value) : '--';
  }
}

function showSettingsBanner(message, type = 'info') {
  const banner = document.getElementById('settings-status-message');
  if (!banner) {
    return;
  }

  if (statusTimeout) {
    clearTimeout(statusTimeout);
  }

  banner.textContent = message;
  banner.className = `settings-status-banner ${type}`;
  banner.style.display = 'block';

  // Auto-hide success or info banners after 6 seconds
  if (type === 'success' || type === 'info') {
    statusTimeout = setTimeout(() => {
      banner.style.display = 'none';
    }, 6000);
  }
}

function showUpdatesBanner(message, type = 'info') {
  const banner = document.getElementById('updates-status-banner');
  if (!banner) {
    return;
  }

  if (updatesStatusTimeout) {
    clearTimeout(updatesStatusTimeout);
  }

  banner.textContent = message;
  banner.className = `settings-status-banner ${type}`;
  banner.style.display = 'block';

  if (type === 'success' || type === 'info') {
    updatesStatusTimeout = setTimeout(() => {
      banner.style.display = 'none';
    }, 6000);
  }
}

function updateUpdaterPreferencesDisplay(settings) {
  if (!settings) {
    return;
  }
  const setChecked = (id, val, fallback) => {
    const el = document.getElementById(id);
    if (el) {
      el.checked = typeof val === 'boolean' ? val : fallback;
    }
  };
  setChecked('toggle-auto-check-updates', settings.auto_check_updates, true);
  setChecked('toggle-auto-install-updates', settings.auto_install_updates, false);
  setChecked('toggle-auto-resolve-config', settings.auto_resolve_config, true);
}

async function mountInstalledVersion() {
  if (cachedUpdateInfo?.current_version) {
    setText('update-current-version', `v${cachedUpdateInfo.current_version}`);
    return;
  }
  try {
    const ver = await getAppVersion();
    if (ver) {
      setText('update-current-version', `v${ver}`);
    }
  } catch {
    // Ignore version lookup error when Tauri app metadata is unavailable.
  }
}

function renderUpdateCheckResult(info) {
  const badge = document.getElementById('update-badge');
  const btnInstall = document.getElementById('btn-install-update');
  const btnInstallText = document.getElementById('btn-install-update-text');
  const btnRelease = document.getElementById('btn-open-release');
  const notesEl = document.getElementById('update-release-notes');

  if (!info) {
    return;
  }

  setText('update-current-version', `v${info.current_version}`);
  setText('update-latest-version', `v${info.latest_version}`);
  setText('update-strategy', info.strategy_label || info.strategy);

  if (badge) {
    badge.className = 'extension-badge';
    if (info.update_available) {
      badge.classList.add('badge-warning');
      badge.textContent = `v${info.latest_version} Available`;
    } else {
      badge.classList.add('badge-success');
      badge.textContent = 'Up to Date';
    }
  }

  if (btnRelease) {
    if (info.release_url) {
      btnRelease.href = info.release_url;
      btnRelease.style.display = 'inline-flex';
    } else {
      btnRelease.style.display = 'none';
    }
  }

  if (btnInstall && btnInstallText) {
    if (info.update_available && info.can_auto_install) {
      btnInstall.style.display = 'inline-flex';
      btnInstallText.textContent = `Install v${info.latest_version}`;
    } else {
      btnInstall.style.display = 'none';
    }
  }

  if (notesEl) {
    const notes = (info.release_notes || '').trim();
    if (notes) {
      notesEl.textContent = notes;
      notesEl.style.display = 'block';
    } else {
      notesEl.style.display = 'none';
    }
  }
}

async function runWarningAction(action, triggerBtn) {
  await runWithState(
    triggerBtn,
    async () => {
      if (action === 'power_migrate_dropin') {
        const res = await invoke('power_migrate_dropin');
        if (!res?.success) {
          throw new Error(res?.error || 'Drop-in migration failed');
        }
        toast('TLP drop-in migrated', {
          detail: '/etc/tlp.d/99-thinkpro-vantage.conf updated.',
          kind: 'ok'
        });
      } else if (action === 'remove_local_shadow_binary') {
        const res = await invoke('remove_local_shadow_binary');
        if (!res?.success) {
          throw new Error(res?.error || 'Could not remove ~/.local/bin shadow binary');
        }
        toast('Shadow binary removed', {
          detail: res.data || 'Launcher will now use /usr/bin/thinkpro-vantage.',
          kind: 'ok'
        });
      } else if (action === 'execute_pam_repair') {
        const res = await invoke('execute_pam_repair');
        if (!res?.success) {
          throw new Error(res?.errors?.join('; ') || res?.message || 'PAM repair failed');
        }
        toast('PAM configuration repaired', { detail: res.message, kind: 'ok' });
      }
      await handleResolveConfigs(null, false);
    },
    { title: 'Configuration action failed' }
  );
}

function actionButtonLabel(action) {
  switch (action) {
    case 'power_migrate_dropin':
      return 'Migrate TLP Drop-In';
    case 'remove_local_shadow_binary':
      return 'Remove Local Shadow';
    case 'execute_pam_repair':
      return 'Repair PAM Config';
    default:
      return 'Resolve';
  }
}

function renderConfigReport(report) {
  const list = document.getElementById('config-health-list');
  if (!list || !report) {
    return;
  }

  list.replaceChildren();
  const resolved = Array.isArray(report.resolved) ? report.resolved : [];
  const warnings = Array.isArray(report.warnings) ? report.warnings : [];

  if (resolved.length === 0 && warnings.length === 0) {
    const okRow = document.createElement('div');
    okRow.className = 'config-health-item is-resolved';
    const msg = document.createElement('span');
    msg.className = 'config-health-msg';
    msg.textContent = 'All detected application, power, PAM, and binary path checks look healthy.';
    okRow.appendChild(msg);
    list.appendChild(okRow);
    list.style.display = 'flex';
    return;
  }

  for (const item of resolved) {
    const row = document.createElement('div');
    row.className = 'config-health-item is-resolved';
    const msg = document.createElement('span');
    msg.className = 'config-health-msg';
    msg.textContent = `Resolved: ${item}`;
    row.appendChild(msg);
    list.appendChild(row);
  }

  for (const warning of warnings) {
    const row = document.createElement('div');
    row.className = `config-health-item ${warning.severity === 'blocking' ? 'is-blocking' : 'is-warning'}`;
    const msg = document.createElement('span');
    msg.className = 'config-health-msg';
    msg.textContent = warning.message;
    row.appendChild(msg);

    if (warning.action) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'btn-secondary btn-small';
      btn.textContent = actionButtonLabel(warning.action);
      btn.addEventListener('click', () => runWarningAction(warning.action, btn));
      row.appendChild(btn);
    }
    list.appendChild(row);
  }

  list.style.display = 'flex';
}

async function handleCheckForUpdates(triggerBtn) {
  await runWithState(
    triggerBtn,
    async () => {
      const res = await invoke('check_for_updates');
      if (!res?.success || !res.data) {
        throw new Error(res?.error || 'Update check failed');
      }
      cachedUpdateInfo = res.data;
      renderUpdateCheckResult(res.data);

      if (res.data.update_available) {
        showUpdatesBanner(
          res.data.can_auto_install
            ? `Version v${res.data.latest_version} is ready to install via ${res.data.strategy_label}.`
            : `Version v${res.data.latest_version} is available for manual download.`,
          'info'
        );
      } else {
        showUpdatesBanner(
          `You are running the latest version (v${res.data.current_version}).`,
          'success'
        );
      }

      if (res.data.shadow_binary_warning) {
        toast('Shadow binary detected', {
          detail: res.data.shadow_binary_warning,
          kind: 'warn',
          timeout: 8000
        });
      }
    },
    { title: 'Failed to check for updates' }
  );
}

async function handleInstallUpdate(triggerBtn) {
  await runWithState(
    triggerBtn,
    async () => {
      showUpdatesBanner(
        'Downloading and installing update... You may be prompted for authentication.',
        'info'
      );
      const res = await invoke('install_app_update');
      if (!res?.success || !res.data) {
        throw new Error(res?.error || 'Update installation failed');
      }
      const data = res.data;
      showUpdatesBanner(data.message, 'success');
      toast('Update installed', { detail: data.message, kind: 'ok', timeout: 8000 });
      for (const warning of data.warnings || []) {
        toast('Update warning', { detail: warning, kind: 'warn', timeout: 8000 });
      }
      const refreshed = await invoke('check_for_updates');
      if (refreshed?.success && refreshed.data) {
        cachedUpdateInfo = refreshed.data;
        renderUpdateCheckResult(refreshed.data);
      }
    },
    { title: 'Failed to install update' }
  );
}

async function handleResolveConfigs(triggerBtn, allowPrivileged) {
  const work = async () => {
    const res = await invoke('auto_resolve_configs', { allowPrivileged });
    if (!res?.success || !res.data) {
      throw new Error(res?.error || 'Configuration check failed');
    }
    cachedConfigReport = res.data;
    renderConfigReport(res.data);

    if (triggerBtn) {
      if (res.data.resolved.length > 0 && res.data.warnings.length === 0) {
        showUpdatesBanner(
          `Resolved ${res.data.resolved.length} configuration issue(s).`,
          'success'
        );
      } else if (res.data.warnings.length > 0) {
        showUpdatesBanner(
          `Found ${res.data.warnings.length} configuration warning(s). Review details below.`,
          'error'
        );
      } else {
        showUpdatesBanner('All checked configurations are healthy.', 'success');
      }
    }
  };

  if (triggerBtn) {
    await runWithState(triggerBtn, work, { title: 'Configuration check failed' });
  } else if (cachedConfigReport) {
    renderConfigReport(cachedConfigReport);
  } else {
    try {
      await work();
    } catch (error) {
      console.error('[Settings View] Config health check failed:', error);
    }
  }
}

/**
 * Non-blocking startup routine for auto-resolve config & auto-update check/install.
 * Runs after `report_frontend_ready` so headless CI tests and window startup never block.
 */
export async function runStartupChecks() {
  let settings = null;
  try {
    settings = await invoke('load_app_settings');
    updateUpdaterPreferencesDisplay(settings);
  } catch (error) {
    console.warn('[Startup] Could not load settings for startup checks:', error);
    return;
  }

  let warnedShadowViaConfig = false;

  if (settings?.auto_resolve_config !== false) {
    try {
      const cfgRes = await invoke('auto_resolve_configs', { allowPrivileged: false });
      if (cfgRes?.success && cfgRes.data) {
        cachedConfigReport = cfgRes.data;
        renderConfigReport(cfgRes.data);

        for (const resolvedItem of cfgRes.data.resolved || []) {
          toast('Configuration auto-resolved', { detail: resolvedItem, kind: 'ok', timeout: 5500 });
        }

        const warnings = cfgRes.data.warnings || [];
        warnedShadowViaConfig = warnings.some((w) => w.action === 'remove_local_shadow_binary');
        for (const w of warnings.slice(0, 2)) {
          toast('Configuration warning', {
            detail: w.message,
            kind: w.severity === 'blocking' ? 'danger' : 'warn',
            timeout: 8000
          });
        }
        if (warnings.length > 2) {
          toast(`${warnings.length - 2} more configuration warning(s)`, {
            detail: 'Open Settings -> Updates & Configuration Health to inspect and resolve.',
            kind: 'warn',
            timeout: 7000
          });
        }
      }
    } catch (error) {
      console.warn('[Startup] Config health check failed:', error);
    }
  }

  if (settings?.auto_check_updates !== false) {
    try {
      const updRes = await invoke('check_for_updates');
      if (updRes?.success && updRes.data) {
        cachedUpdateInfo = updRes.data;
        renderUpdateCheckResult(updRes.data);

        if (updRes.data.shadow_binary_warning && !warnedShadowViaConfig) {
          toast('Shadow binary warning', {
            detail: updRes.data.shadow_binary_warning,
            kind: 'warn',
            timeout: 8000
          });
        }

        if (updRes.data.update_available) {
          if (settings.auto_install_updates && updRes.data.can_auto_install) {
            toast(`Installing v${updRes.data.latest_version}...`, {
              detail: `Using ${updRes.data.strategy_label}. Authentication may be requested.`,
              kind: 'info',
              timeout: 7000
            });
            const inst = await invoke('install_app_update');
            if (inst?.success && inst.data) {
              toast('Update installed', { detail: inst.data.message, kind: 'ok', timeout: 8000 });
              for (const warning of inst.data.warnings || []) {
                toast('Update warning', { detail: warning, kind: 'warn', timeout: 8000 });
              }
            } else {
              toast('Auto-install failed', {
                detail: inst?.error || 'Open Settings to install manually.',
                kind: 'danger',
                timeout: 8000
              });
            }
          } else {
            toast(`Update available: v${updRes.data.latest_version}`, {
              detail: `Installed: v${updRes.data.current_version}. Open Settings to install.`,
              kind: 'info',
              timeout: 7000
            });
          }
        }
      }
    } catch (error) {
      console.warn('[Startup] Update check skipped or offline:', error);
    }
  }
}
