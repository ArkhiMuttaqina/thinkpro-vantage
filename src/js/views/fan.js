// Fan Control View
const { invoke } = window.__TAURI__.core;
import { elements } from '../dom.js';
import { setState, getState } from '../state.js';
import { showStatus, escapeHtml } from '../utils.js';
import { initFanCurve, startCurveMode, stopCurveMode } from '../fanCurve.js';

export function setupFanControl() {
  elements.slider.addEventListener('input', (e) => {
    elements.sliderValue.textContent = e.target.value;
  });

  elements.slider.addEventListener('change', (e) => {
    setFanMode('manual', e.target.value);
  });

  elements.btnAuto.addEventListener('click', () => setFanMode('auto'));
  elements.btnManual.addEventListener('click', () => setFanMode('manual', elements.slider.value));
  elements.btnCurve.addEventListener('click', () => setFanMode('curve'));
  elements.btnFull.addEventListener('click', () => setFanMode('full'));

  elements.btnGrantPermissions.addEventListener('click', async () => {
    await tryUpdatePermissions();
  });

  const fixModuleButton = document.getElementById('btn-fix-fan-module');
  if (fixModuleButton) {
    fixModuleButton.addEventListener('click', async () => {
      await fixFanModule(fixModuleButton);
    });
  }

  // Initialize fan curve editor
  initFanCurve();

  // Listen for external fan speed changes (from top bar indicator or CLI)
  if (window.__TAURI__?.event?.listen) {
    window.__TAURI__.event.listen('fan-speed-changed', (event) => {
      const sp = event.payload?.speed;
      if (!sp) {
        return;
      }
      setState('lastFanSpeedSet', sp);
      updateUIFromFanLevel(sp);
    });

    // Supervisor escalations: the requested level could not be applied. The
    // badge must stop claiming the mode is active, because the hardware is not
    // in it — a stale "MAX" is how the fan read 0 RPM while the UI said full.
    window.__TAURI__.event.listen('fan-supervisor-error', (event) => {
      const message = event.payload?.error;
      if (!message) {
        return;
      }
      showStatus(message, 'error');
      setState('lastFanSpeedSet', null);
      elements.currentMode.textContent = 'FAILED';
    });
  }
}

export async function checkInitialPermissions() {
  try {
    const response = await invoke('check_permissions');
    if (!response.success || !response.data) {
      elements.permissionHelper.style.display = 'flex';
    } else {
      elements.permissionHelper.style.display = 'none';
    }
  } catch (error) {
    console.error('[Permissions] Check failed:', error);
  }
  await refreshFanModuleBanner();
}

/**
 * The one fan problem that permissions cannot fix.
 *
 * get_fan_capability separates three states: writes work, the module needs
 * fan_control=1, or there is no fan interface at all. Only the middle state has
 * a fix this app can apply, and only until the setting is on disk -- after that
 * what remains is a module reload or a reboot, which is not something the app
 * may claim to have done.
 */
export async function refreshFanModuleBanner() {
  const banner = document.getElementById('module-banner');
  const fixButton = document.getElementById('btn-fix-fan-module');
  if (!banner) {
    return;
  }

  try {
    const response = await invoke('get_fan_capability');
    const capability = response?.data ?? null;
    if (!capability || capability.readiness !== 'needs_module_param') {
      banner.style.display = 'none';
      return;
    }

    const text = document.getElementById('module-banner-text');
    const title = document.getElementById('module-banner-title');
    if (text) {
      text.textContent = capability.message;
    }
    if (title) {
      title.textContent = capability.modprobe_conf_present
        ? 'Fan control is configured but not active yet'
        : 'Fan control needs a kernel module setting';
    }
    if (fixButton) {
      fixButton.style.display = capability.modprobe_conf_present ? 'none' : '';
    }
    banner.style.display = 'flex';
  } catch (error) {
    console.error('[Fan] Capability check failed:', error);
  }
}

/**
 * Write the module parameter, then report what is left to do.
 *
 * The reload inside enable_fan_control can fail while the module is held open by
 * something else, in which case the setting is written and a reboot finishes the
 * job; the backend's message is passed through rather than replaced.
 */
export async function fixFanModule(button) {
  const original = button.textContent;
  button.disabled = true;
  button.textContent = 'Fixing…';

  try {
    const response = await invoke('enable_fan_control');
    if (!response.success) {
      throw new Error(response.error || 'The fix did not run');
    }
    showStatus(response.data || 'Module setting written. Reload the module or reboot.', 'success');
    await refreshFanModuleBanner();
    await checkInitialPermissions();
  } catch (error) {
    showStatus(String(error?.message ?? error), 'error');
  } finally {
    button.disabled = false;
    button.textContent = original;
  }
}

export async function updateSensorData() {
  try {
    const response = await invoke('get_sensor_data');

    if (response.success && response.data) {
      updateTemperatureDisplay(response.data.temps);
      updateFanDisplay(response.data.fans);
    }
  } catch (error) {
    console.error('[Sensors] Update failed:', error);
  }
}

function updateTemperatureDisplay(temps) {
  elements.tempMetrics.innerHTML = '';

  if (Object.keys(temps).length === 0) {
    elements.tempMetrics.innerHTML =
      '<div class="metric-row"><span class="metric-label">No data</span></div>';
    return;
  }

  Object.entries(temps)
    .sort((a, b) => a[0].localeCompare(b[0]))
    .forEach(([label, value]) => {
      const row = document.createElement('div');
      row.className = 'metric-row';
      row.innerHTML = `
      <span class="metric-label">${escapeHtml(label)}</span>
      <span class="metric-value">${escapeHtml(value)}</span>
    `;
      elements.tempMetrics.appendChild(row);
    });
}

function updateFanDisplay(fans) {
  elements.fanMetrics.innerHTML = '';

  if (Object.keys(fans).length === 0) {
    elements.fanMetrics.innerHTML =
      '<div class="metric-row"><span class="metric-label">No data</span></div>';
    return;
  }

  if (fans.level && !getState('fanControlInProgress')) {
    updateUIFromFanLevel(fans.level);
  }

  const sortOrder = ['Fan1', 'status', 'level'];
  Object.entries(fans)
    .sort((a, b) => {
      const indexA = sortOrder.indexOf(a[0]);
      const indexB = sortOrder.indexOf(b[0]);
      if (indexA !== -1 && indexB !== -1) {
        return indexA - indexB;
      }
      if (indexA !== -1) {
        return -1;
      }
      if (indexB !== -1) {
        return 1;
      }
      return a[0].localeCompare(b[0]);
    })
    .forEach(([label, value]) => {
      const row = document.createElement('div');
      row.className = label === 'Fan1' ? 'metric-row highlight' : 'metric-row';
      row.innerHTML = `
        <span class="metric-label">${escapeHtml(label)}</span>
        <span class="metric-value">${escapeHtml(value)}</span>
      `;
      elements.fanMetrics.appendChild(row);
    });
}

/**
 * One spelling for one hardware state.
 *
 * /proc/acpi/ibm/fan prints "disengaged" for the EC FULLSPEED bit no matter
 * which command set it, so the UI cannot tell `level full-speed` from
 * `level 7` — and it must not try. Anything that compares a reading against a
 * target goes through here.
 */
export function canonicalFanLevel(value) {
  const v = String(value ?? '')
    .trim()
    .toLowerCase();
  if (v === 'disengaged' || v === 'full-speed' || v === 'full' || v === 'max') {
    return 'full-speed';
  }
  return v;
}

function updateUIFromFanLevel(level) {
  const currentMode = getState('currentFanMode');

  // Don't override curve mode when it's setting speeds automatically
  if (currentMode === 'curve') {
    return;
  }

  const levelStr = canonicalFanLevel(level);

  // Detect external changes (e.g. from MCP server) by comparing the actual
  // hardware level with what the UI last set. If they differ, clear the cache
  // so the user can set the same mode again. Both sides go through
  // `canonicalFanLevel` so `level full-speed` (which /proc spells "disengaged")
  // compares equal to the "full-speed" the UI sent, instead of clearing the
  // cache every second and making the buttons flip between MAX and LEVEL 7.
  const lastSet = getState('lastFanSpeedSet');
  if (lastSet !== null && canonicalFanLevel(lastSet) !== canonicalFanLevel(levelStr)) {
    setState('lastFanSpeedSet', null);
  }

  [elements.btnAuto, elements.btnManual, elements.btnCurve, elements.btnFull].forEach((btn) => {
    btn.classList.remove('active');
  });

  if (levelStr === 'auto') {
    setState('currentFanMode', 'auto');
    elements.btnAuto.classList.add('active');
    elements.currentMode.textContent = 'AUTO';
    elements.sliderSection.style.display = 'none';
    elements.curveSection.style.display = 'none';
  } else if (levelStr === 'full-speed') {
    setState('currentFanMode', 'full');
    elements.btnFull.classList.add('active');
    elements.currentMode.textContent = 'MAX';
    elements.sliderSection.style.display = 'none';
    elements.curveSection.style.display = 'none';
  } else if (!isNaN(parseInt(levelStr, 10))) {
    setState('currentFanMode', 'manual');
    const numLevel = parseInt(levelStr, 10);
    elements.slider.value = numLevel;
    elements.sliderValue.textContent = numLevel;
    elements.btnManual.classList.add('active');
    elements.currentMode.textContent = `LEVEL ${numLevel}`;
    elements.sliderSection.style.display = 'block';
    elements.curveSection.style.display = 'none';
  }
}

async function setFanMode(mode, level = null) {
  if (getState('fanControlInProgress')) {
    showStatus('Please wait...', 'info');
    return;
  }

  // When leaving curve mode, reset the speed cache since the background task
  // may have changed the fan level independently
  if (getState('currentFanMode') === 'curve' && mode !== 'curve') {
    setState('lastFanSpeedSet', null);
  }

  setState('currentFanMode', mode);

  [elements.btnAuto, elements.btnManual, elements.btnCurve, elements.btnFull].forEach((btn) => {
    btn.classList.remove('active');
  });

  let speedValue;
  let statusText;

  switch (mode) {
    case 'auto': {
      await stopCurveMode();
      elements.btnAuto.classList.add('active');
      elements.currentMode.textContent = 'AUTO';
      elements.sliderSection.style.display = 'none';
      elements.curveSection.style.display = 'none';
      speedValue = 'auto';
      statusText = 'Fan mode: Auto';

      // Save to settings
      const { updateSetting } = await import('../settingsManager.js');
      await updateSetting('fan_mode', 'auto');
      await updateSetting('fan_curve_enabled', false);
      break;
    }

    case 'manual': {
      await stopCurveMode();
      elements.btnManual.classList.add('active');
      speedValue = level || elements.slider.value;
      elements.currentMode.textContent = `LEVEL ${speedValue}`;
      elements.sliderSection.style.display = 'block';
      elements.curveSection.style.display = 'none';
      statusText = `Fan level: ${speedValue}`;

      // Save to settings
      const { updateSetting: updateSettingManual } = await import('../settingsManager.js');
      await updateSettingManual('fan_mode', 'manual');
      await updateSettingManual('fan_level', parseInt(speedValue, 10));
      await updateSettingManual('fan_curve_enabled', false);
      break;
    }

    case 'curve': {
      elements.btnCurve.classList.add('active');
      elements.currentMode.textContent = 'CURVE';
      elements.sliderSection.style.display = 'none';
      elements.curveSection.style.display = 'block';

      // Initialize canvas when curve section becomes visible
      // Use requestAnimationFrame to ensure DOM is updated
      requestAnimationFrame(async () => {
        await initFanCurve();
        await startCurveMode();
      });

      // Save to settings
      const { updateSetting: updateSettingCurve } = await import('../settingsManager.js');
      await updateSettingCurve('fan_mode', 'curve');
      await updateSettingCurve('fan_curve_enabled', true);

      showStatus('Fan curve mode active', 'success');
      return; // Don't set fan speed directly, curve mode handles it
    }

    case 'full': {
      await stopCurveMode();
      elements.btnFull.classList.add('active');
      elements.currentMode.textContent = 'MAX';
      elements.sliderSection.style.display = 'none';
      elements.curveSection.style.display = 'none';
      speedValue = 'full-speed';
      statusText = 'Fan mode: Maximum';

      // Save to settings
      const { updateSetting: updateSettingFull } = await import('../settingsManager.js');
      await updateSettingFull('fan_mode', 'full');
      await updateSettingFull('fan_curve_enabled', false);
      break;
    }
  }

  if (canonicalFanLevel(getState('lastFanSpeedSet')) === canonicalFanLevel(speedValue)) {
    showStatus(statusText, 'success');
    return;
  }

  setState('fanControlInProgress', true);
  setState('lastFanSpeedSet', speedValue);

  showStatus('Setting fan speed...', 'info');

  try {
    const response = await invoke('set_fan_speed', { speed: speedValue });

    if (response.success) {
      showStatus(statusText, 'success');
      await new Promise((resolve) => setTimeout(resolve, 500));
      await updateSensorData();
    } else {
      showStatus(`Error: ${response.error}`, 'error');
      setState('lastFanSpeedSet', null);

      if (response.error && response.error.includes('Permission')) {
        elements.permissionHelper.style.display = 'flex';
      }
    }
  } catch (error) {
    showStatus(`Error: ${error}`, 'error');
    setState('lastFanSpeedSet', null);
  } finally {
    setState('fanControlInProgress', false);
  }
}

export { setFanMode };

async function tryUpdatePermissions() {
  try {
    showStatus('Setting up permissions...', 'info');

    // Use the comprehensive setup that handles sysfs + fan helper + polkit rule
    const response = await invoke('setup_permissions');

    if (response.success) {
      showStatus('✓ Permissions granted! Please restart for full effect.', 'success');
      elements.permissionHelper.style.display = 'none';
    } else {
      showStatus(`Failed: ${response.error}`, 'error');
    }
  } catch (error) {
    showStatus(`Error: ${error}`, 'error');
  }
}

export function startAutoUpdate() {
  // Guard against double-start: switching to the fan view twice without a hide
  // in between would otherwise leak a second interval polling the same files.
  stopAutoUpdate();
  updateSensorData();
  const interval = setInterval(updateSensorData, 1000);
  setState('updateInterval', interval);
}

export function stopAutoUpdate() {
  const interval = getState('updateInterval');
  if (interval) {
    clearInterval(interval);
    setState('updateInterval', null);
  }
}
