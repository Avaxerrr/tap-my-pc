'use strict';
const $ = id => document.getElementById(id);
// Only legacy migration reads a bearer credential. New sessions use an HttpOnly cookie.
let legacyCredential = '';
try { legacyCredential = localStorage.getItem('tapMyPcToken') || localStorage.getItem('pcRemoteToken') || ''; } catch { }
let session = 0, sessionCounter = 0, sessionChecked = false, restoringSession = null;
function forgetLegacyCredential() {
  legacyCredential = '';
  try { localStorage.removeItem('tapMyPcToken'); localStorage.removeItem('pcRemoteToken'); } catch { }
}
let state = null, busy = false, connected = false, refreshPromise = null;
let controlsPromise = null, controlsLoading = false;
let toastTimer, lastSequence = null, pendingDueAt = null, clockOffset = 0;

function notice(message, phase = 'info', popup = true) {
  $('notice').textContent = message;
  $('notice').classList.toggle('error', phase === 'error');
  if (!popup) return;
  clearTimeout(toastTimer);
  $('action-toast').hidden = false;
  $('action-toast').dataset.phase = phase;
  $('action-indicator').textContent = phase === 'running' ? '' : phase === 'error' ? '!' : '✓';
  $('action-message').textContent = message;
  if (phase !== 'running' && phase !== 'error') toastTimer = setTimeout(() => { $('action-toast').hidden = true; }, 5000);
}

function setConnected(value) {
  connected = value;
  $('connection').textContent = value ? busy ? '● Sending…' : '● Connected' : 'Not connected';
  $('connection').classList.toggle('online', value);
  $('remote').setAttribute('aria-busy', String(busy));
  document.querySelectorAll('#remote button,#remote input,#remote select').forEach(el => { el.disabled = !value || busy; });
  $('disconnect').disabled = false;
  $('refresh-stats').disabled ||= readingStats;
  $('send-wake').disabled ||= !state?.wakeRelayAvailable;
  $('wake-target').disabled ||= !state?.wakeRelayAvailable;
  if (value && state) {
    ['volume', 'mute', 'volume-down', 'volume-up'].forEach(id => { $(id).disabled ||= !state.capabilities.audio; });
    document.querySelectorAll('[data-power],#timer-action option').forEach(el => {
      const action = el.dataset.power || el.value;
      el.disabled ||= action === 'Sleep' && !state.capabilities.sleep || action === 'Hibernate' && !state.capabilities.hibernate;
    });
    document.querySelectorAll('[data-device-control],#audio-output,#apply-output,#refresh-devices').forEach(el => { el.disabled ||= controlsLoading; });
    $('apply-output').disabled ||= !$('audio-output').value;
    document.querySelectorAll('[data-supported]').forEach(el => { el.disabled ||= el.dataset.supported !== 'true'; });
    $('bluetooth-on').disabled ||= !state.bluetooth?.canControl || state.bluetooth?.state === 'On';
    $('bluetooth-off').disabled ||= !state.bluetooth?.canControl || state.bluetooth?.state === 'Off';
    $('display-off').disabled ||= !state.capabilities.display;
    document.querySelectorAll('[data-media]').forEach(el => { el.disabled ||= !state.capabilities.media; });
  }
}

async function api(path, method = 'GET', body, migrationCredential) {
  const requestSession = session;
  const response = await fetch('/api/v1' + path, {
    method, cache: 'no-store',
    credentials: 'same-origin',
    headers: { 'X-TapMyPC-Browser': '1', ...(migrationCredential ? { Authorization: 'Bearer ' + migrationCredential } : {}), ...(body !== undefined ? { 'Content-Type': 'application/json' } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body), signal: AbortSignal.timeout(8000)
  });
  let result = {};
  try { result = await response.json(); } catch { /* HTTP status remains authoritative. */ }
  if (!response.ok) {
    if (response.status === 401 && path !== '/browser/pair' && requestSession && session === requestSession) {
      session = 0;
      state = null;
      lastSequence = null;
      renderPairing();
    }
    const error = new Error(result.error || 'Request failed (' + response.status + ').');
    error.status = response.status;
    throw error;
  }
  return result;
}

function renderPairing() {
  $('pairing').hidden = !!session;
  $('remote').hidden = !session;
  $('test-paired').hidden = !session;
  if (!session) {
    setConnected(false);
    pendingDueAt = null;
    lastStatsSample = '';
    $('stats-message').textContent = 'Waiting for PC stats…';
    $('stats-list').replaceChildren();
  }
}


function renderTestStatus(message, failed = false) {
  $('test-status').textContent = message;
  $('test-status').classList.toggle('error', failed);
}

function renderTestDetails(snapshot) {
  const network = snapshot.networkConnection;
  const wake = network?.wakeOnLan;
  $('test-host').textContent = [snapshot.pcName, snapshot.serverVersion].filter(Boolean).join(' · ');
  $('test-lan').textContent = network?.localAddress || 'Unavailable';
  $('test-tailnet').textContent = network?.tailscaleAddress || 'Unavailable';
  $('test-last-seen').textContent = new Date().toLocaleTimeString();
  $('test-wake-mac').textContent = wake?.mac || 'Unavailable';
  $('test-wake-destination').textContent = wake ? wake.destination + ':' + wake.port : 'Unavailable';
  const activity = (snapshot.activity || []).slice(0, 8).map(item =>
    new Date(item.at).toLocaleTimeString() + ' · ' + item.phase + ' · ' + item.message);
  if (!activity.length) activity.push('No recent activity');
  const list = $('test-activity');
  if (activity.length !== list.children.length || activity.some((line, index) => list.children[index].textContent !== line)) {
    list.replaceChildren(...activity.map(line => element('li', line)));
  }
  const powerError = snapshot.scheduler.lastError;
  $('wake-relay-note').textContent = snapshot.wakeRelayAvailable
    ? "Send a magic packet from this PC to another PC on its local network. Enter the target's MAC address."
    : 'Start local network connections on this awake PC to send a wake packet.';
  $('test-power-error').hidden = !powerError;
  $('test-power-error').textContent = powerError || '';
}

function connectionFailure(error) {
  if (error.name === 'TimeoutError') return 'Timed out waiting for the TapMyPC API.';
  if (error instanceof TypeError) return 'Browser could not reach the TapMyPC API.';
  return error.message;
}

async function checkConnection() {
  if (session && busy) return;
  const button = $('test-connection');
  button.disabled = true;
  renderTestStatus('Checking…');
  const started = performance.now();
  try {
    if (session) {
      await refresh(true);
    } else {
      try { await api('/status'); }
      catch (error) { if (error.status !== 401) throw error; }
      if (!session) renderTestStatus('Reached the API in ' + Math.round(performance.now() - started) + ' ms. Pair to read PC status.');
    }
  } catch (error) {
    if (!session) renderTestStatus(connectionFailure(error), true);
  } finally {
    button.disabled = false;
  }
}

let readingStats = false;
let lastStatsSample = '';

async function readStats() {
  if (!connected || busy || readingStats || !$('stats-panel').open || document.hidden) return;
  readingStats = true;
  $('refresh-stats').disabled = true;
  const requestSession = session;
  try {
    const { snapshot, stale } = await api('/monitoring');
    if (session !== requestSession) return;
    const metrics = snapshot?.metrics?.filter(metric => metric.available) || [];
    if (!metrics.length) {
      $('stats-list').replaceChildren();
      lastStatsSample = '';
      $('stats-message').textContent = 'No readings available. On this PC, start PC Stats Tray and choose Show Stats → Local apps.';
      return;
    }

    lastStatsSample = new Date(snapshot.generatedAtUtc).toLocaleString();
    $('stats-message').textContent = (stale ? 'Stale sample · ' : 'Sample · ') + lastStatsSample;
    $('stats-list').replaceChildren(...metrics.flatMap(metric => [
      element('dt', metric.label), element('dd', String(metric.value ?? '—'))
    ]));
  } catch (error) {
    if (session === requestSession) {
      $('stats-message').textContent = connectionFailure(error) + (lastStatsSample ? ' Last sample · ' + lastStatsSample : '');
    }
  } finally {
    readingStats = false;
    setConnected(connected);
  }
}

function minimumPowerDelay(action) {
  return ['Shutdown', 'Restart'].includes(action) ? 10 : 3;
}

function updateTimerBounds() {
  const delay = $('timer-delay');
  const seconds = $('timer-unit').value === '1';
  delay.min = seconds ? minimumPowerDelay($('timer-action').value) : 1;
  delay.max = seconds ? 86400 : 1440;
}

function renderAudio(audio) {
  $('volume-value').textContent = audio ? audio.volume + '%' : '—';
  if (document.activeElement !== $('volume') && audio) $('volume').value = audio.volume;
  $('mute').textContent = audio?.muted ? 'Unmute' : 'Mute';
}

function renderCountdown() {
  if (!state?.scheduler.pending || !pendingDueAt || !session) return;
  const seconds = Math.max(0, Math.ceil((pendingDueAt - (Date.now() + clockOffset)) / 1000));
  const action = state.scheduler.pending.action;
  const remaining = Math.floor(seconds / 60) + 'm ' + seconds % 60 + 's';
  $('pending-label').textContent = seconds ? action + ' in ' + remaining : action + ' request is due. Waiting for the PC…';
  $('live-action-title').textContent = action + (seconds ? ' scheduled' : ' is due');
  $('live-action-time').textContent = seconds ? remaining + ' remaining · cancel before it starts' : 'The PC may disconnect as Windows handles the request.';
}

async function refresh(force = false) {
  if (!session && !sessionChecked) return restoreSession();
  if (!session || busy || (!force && document.hidden)) return;
  if (refreshPromise) return refreshPromise;
  refreshPromise = (async () => {
    try {
      const wasConnected = connected;
      const started = performance.now();
      const requestSession = session;
      const snapshot = await api('/status');
      if (requestSession !== session) return;
      state = snapshot;
      renderTestDetails(state);
      renderTestStatus('Connected · ' + Math.round(performance.now() - started) + ' ms');
      $('pc-name').textContent = state.pcName;
      renderAudio(state.audio);
      const bluetooth = state.bluetooth;
      $('bluetooth-state').textContent = bluetooth?.state || 'Unavailable';
      $('bluetooth-detail').textContent = bluetooth?.message || "Control the PC's Bluetooth. Turning it off disconnects Bluetooth headphones, mice, and keyboards.";
      const pending = state.scheduler.pending;
      $('pending').hidden = !pending;
      $('live-action').hidden = !pending;
      pendingDueAt = pending ? Date.parse(pending.dueAt) : null;
      clockOffset = Date.parse(state.serverTime) - Date.now();
      renderCountdown();
      const latest = state.activity?.[0];
      if (latest && lastSequence !== null && latest.sequence > lastSequence) {
        notice(latest.message, latest.phase === 'Failed' ? 'error' : latest.phase === 'Running' ? 'running' : 'success');
      } else if (!wasConnected) notice('Connected. Your remote is ready.', 'info', false);
      if (latest) lastSequence = latest.sequence;
      setConnected(true);
      if (!wasConnected) {
        void readStats();
        await refreshControls();
      }
    } catch (error) {
      setConnected(false);
      renderTestStatus(connectionFailure(error), true);
      if (session) $('stats-message').textContent = lastStatsSample ? 'PC offline · Last sample ' + lastStatsSample : 'PC offline';
      const power = state?.scheduler.pending;
      notice(power ? 'PC disconnected. The scheduled ' + power.action.toLowerCase() + ' may have started. Check whether it reconnects after wake.' : connectionFailure(error), 'error');
    } finally { refreshPromise = null; }
  })();
  return refreshPromise;
}

async function command(path, method, body, pendingMessage, button) {
  if (busy || !connected) return;
  // Let an in-flight status read finish before sending a new mutation, so an older snapshot cannot overwrite its result.
  busy = true;
  setConnected(connected);
  button?.classList.add('is-running');
  notice(pendingMessage, 'running');
  try {
    if (refreshPromise) await refreshPromise;
    if (controlsPromise) await controlsPromise;
    if (!session) throw new Error('Pair this phone again before sending commands.');
    const result = await api(path, method, body);
    const feedback = result.feedback;
    if (feedback?.audio) { if (state) state.audio = feedback.audio; renderAudio(feedback.audio); }
    if (feedback) lastSequence = feedback.sequence;
    notice(feedback?.message || (method === 'DELETE' ? 'Canceled. The pending power action will not run.' : body?.action + ' scheduled on your PC. You can cancel it below.'), 'success');
  } catch (error) {
    notice(error.name === 'TimeoutError' ? 'No response yet. The command may have reached your PC; check its status before retrying.' : error.message, 'error');
  } finally {
    if (/^\/(audio\/output|monitors\/|shortcuts\/)/.test(path)) await refreshControls();
    busy = false;
    button?.classList.remove('is-running');
    setConnected(connected);
    await refresh(true);
  }
}

async function confirmPower(action, delaySeconds, button) {
  if (!connected || busy) return;
  $('confirm-title').textContent = action + ' this PC?';
  $('confirm-description').textContent = 'This will run in ' + delaySeconds + ' seconds. Both devices will show the pending action. You can cancel before it starts. Unsaved work may block shutdown or restart.';
  const dialog = $('confirm-dialog');
  dialog.returnValue = 'cancel';
  const accepted = new Promise(resolve => dialog.addEventListener('close', () => resolve(dialog.returnValue === 'confirm'), { once: true }));
  dialog.showModal();
  if (await accepted) await command('/power', 'POST', { action, delaySeconds, confirmed: true }, 'Scheduling ' + action.toLowerCase() + '…', button);
}

$('pair-form').addEventListener('submit', async event => {
  event.preventDefault();
  const button = event.submitter;
  button.disabled = true;
  notice('Connecting to your PC…', 'running');
  try {
    const result = await api('/browser/pair', 'POST', { code: $('pair-code').value, name: $('device-name').value });
    session = ++sessionCounter; sessionChecked = true;
    forgetLegacyCredential();
    $('pair-code').value = '';
    renderPairing();
    await refresh(true);
    if (connected) notice('Paired. Your phone is ready to control this PC.', 'success');
  } catch (error) { notice(error.message, 'error'); }
  finally { button.disabled = false; }
});
$('volume').addEventListener('input', () => { $('volume-value').textContent = $('volume').value + '%'; });
$('volume').addEventListener('change', event => command('/audio/volume', 'PUT', { volume: Number($('volume').value) }, 'Setting volume to ' + $('volume').value + '%…', event.currentTarget));
for (const [id, direction] of [['volume-down', 'Down'], ['volume-up', 'Up']]) $(id).addEventListener('click', event => command('/audio/step', 'POST', { direction }, 'Turning volume ' + direction.toLowerCase() + '…', event.currentTarget));
$('mute').addEventListener('click', event => command('/audio/mute', 'PUT', { muted: !state?.audio?.muted }, state?.audio?.muted ? 'Unmuting audio…' : 'Muting audio…', event.currentTarget));
document.querySelectorAll('[data-media]').forEach(button => button.addEventListener('click', () => command('/media', 'POST', { action: button.dataset.media }, 'Sending media command…', button)));
for (const [id, enabled] of [['bluetooth-on', true], ['bluetooth-off', false]]) $(id).addEventListener('click', async event => {
  if (!enabled && !window.confirm('Turn off Bluetooth on this PC? Bluetooth headphones, mice, and keyboards will disconnect.')) return;
  await command('/bluetooth', 'PUT', { enabled }, 'Turning Bluetooth ' + (enabled ? 'on' : 'off') + '…', event.currentTarget);
});
$('display-off').addEventListener('click', event => command('/display/off', 'POST', {}, 'Requesting monitors off…', event.currentTarget));
document.querySelectorAll('[data-power]').forEach(button => button.addEventListener('click', () => confirmPower(button.dataset.power, minimumPowerDelay(button.dataset.power), button)));
$('timer-action').addEventListener('change', updateTimerBounds);
$('timer-unit').addEventListener('change', updateTimerBounds);
$('timer-form').addEventListener('submit', event => {
  event.preventDefault();
  confirmPower($('timer-action').value, Number($('timer-delay').value) * Number($('timer-unit').value), event.submitter);
});
function cancelTimer(event) { if (state?.scheduler.pending) command('/power/' + state.scheduler.pending.id, 'DELETE', undefined, 'Canceling the pending action…', event.currentTarget); }
$('cancel-timer').addEventListener('click', cancelTimer);
$('cancel-live-action').addEventListener('click', cancelTimer);
$('dismiss-toast').addEventListener('click', () => { $('action-toast').hidden = true; });
$('disconnect').addEventListener('click', async () => {
  if (busy) return;
  try {
    await api('/browser/session', 'DELETE');
    forgetLegacyCredential(); session = 0; sessionChecked = true; state = null; lastSequence = null;
    renderPairing();
    renderTestStatus('Ready to check');
    notice('Connection forgotten in this browser. Revoke it on the PC to invalidate its credential.');
  } catch (error) { notice('Could not forget this connection. Reconnect to the PC and try again. ' + error.message, 'error'); }
});
$('test-origin').textContent = location.origin;
$('test-connection').addEventListener('click', checkConnection);
$('refresh-stats').addEventListener('click', readStats);
$('stats-panel').addEventListener('toggle', readStats);
$('wake-form').addEventListener('submit', event => {
  event.preventDefault();
  if (!state?.wakeRelayAvailable) return;
  command('/wake', 'POST', { mac: $('wake-target').value.trim() }, 'Sending wake packet…', event.submitter);
});
updateTimerBounds();
renderPairing();
void restoreSession();
setInterval(refresh, 2000);
setInterval(renderCountdown, 1000);
setInterval(readStats, 5000);
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) {
    refresh();
    readStats();
  }
});

function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}

async function refreshControls() {
  if (!session) return;
  if (controlsPromise) return controlsPromise;
  controlsLoading = true;
  setConnected(connected);
  const requestSession = session;
  controlsPromise = (async () => {
    try {
      const results = await Promise.allSettled([api('/audio/outputs'), api('/monitors'), api('/shortcuts')]);
      if (requestSession !== session) return;
      if (results[0].status === 'fulfilled') {
        const outputs = results[0].value;
        const select = $('audio-output');
        select.replaceChildren();
        for (const output of outputs) {
          const option = element('option', output.name + (output.isDefault ? ' · Current' : ''));
          option.value = output.id;
          option.selected = output.isDefault;
          select.append(option);
        }
        if (!outputs.length) {
          const option = element('option', 'No audio outputs available'); option.value = ''; select.append(option);
        }
      }
      if (results[1].status === 'fulfilled') renderMonitors(results[1].value);
      if (results[2].status === 'fulfilled') {
        const shortcuts = results[2].value;
        $('shortcut-empty').hidden = shortcuts.length > 0;
        $('shortcut-list').replaceChildren();
        for (const shortcut of shortcuts) {
          const button = element('button', shortcut.name);
          button.dataset.deviceControl = '';
          button.dataset.shortcut = shortcut.id;
          button.append(element('small', shortcut.kind === 'Website' ? 'Website ↗' : 'Application ↗'));
          button.addEventListener('click', () => command('/shortcuts/' + encodeURIComponent(shortcut.id) + '/launch', 'POST', {}, 'Opening ' + shortcut.name + '…', button));
          $('shortcut-list').append(button);
        }
      }
      const failures = results.filter(r => r.status === 'rejected');
      if (failures.length) notice('Some device controls could not load. ' + failures[0].reason.message, 'error');
    } catch (error) {
      notice('Could not refresh devices. ' + error.message, 'error');
    } finally {
      controlsLoading = false; controlsPromise = null; setConnected(connected);
    }
  })();
  return controlsPromise;
}

function renderMonitors(monitors) {
  const list = $('monitor-list');
  list.replaceChildren();
  if (!monitors.length) { list.append(element('p', 'No monitors detected.')); return; }
  for (const monitor of monitors) {
    const card = element('div', undefined, 'monitor-controls');
    card.dataset.monitor = monitor.id;
    card.append(element('h3', monitor.name));
    const label = element('label', 'Brightness');
    const value = element('span', monitor.brightness === null ? 'Unavailable' : monitor.brightness + '%');
    label.append(value);
    const slider = element('input');
    slider.type = 'range'; slider.min = '0'; slider.max = '100'; slider.value = monitor.brightness ?? 50;
    slider.setAttribute('aria-label', monitor.name + ' brightness');
    slider.dataset.deviceControl = ''; slider.dataset.supported = String(monitor.canSetBrightness);
    slider.addEventListener('input', () => { value.textContent = slider.value + '%'; });
    slider.addEventListener('change', () => command('/monitors/brightness', 'PUT', { id: monitor.id, brightness: Number(slider.value) }, 'Setting monitor brightness…', slider));
    card.append(label, slider);
    const row = element('div', undefined, 'row');
    for (const enabled of [true, false]) {
      const button = element('button', enabled ? 'Turn on' : 'Turn off');
      button.dataset.deviceControl = '';
      button.dataset.supported = String(monitor.canSetPower && monitor.isOn !== enabled);
      button.dataset.monitorPower = String(enabled);
      button.addEventListener('click', () => command('/monitors/power', 'PUT', { id: monitor.id, enabled }, 'Turning monitor ' + (enabled ? 'on' : 'off') + '…', button));
      row.append(button);
    }
    card.append(row);
    if (monitor.message) card.append(element('p', monitor.message, 'device-note'));
    list.append(card);
  }
}
$('refresh-devices').addEventListener('click', () => { if (!busy) refreshControls(); });
$('apply-output').addEventListener('click', event => command('/audio/output', 'PUT', { id: $('audio-output').value }, 'Switching audio output…', event.currentTarget));

async function restoreSession() {
  if (restoringSession) return restoringSession;
  restoringSession = (async () => {
    try {
      if (legacyCredential) {
        try { await api('/browser/session', 'POST', {}, legacyCredential); forgetLegacyCredential(); }
        catch (error) {
          if (error.status !== 401) throw error;
          forgetLegacyCredential();
        }
      }
      await api('/browser/session');
      session = ++sessionCounter; sessionChecked = true;
      renderPairing();
      await refresh(true);
    } catch (error) {
      if (error.status === 401) sessionChecked = true;
      else notice(connectionFailure(error), 'error');
    } finally { restoringSession = null; }
  })();
  return restoringSession;
}
