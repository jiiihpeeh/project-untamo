// Dependency-free browser smoke test for the Leptos web app using the Chrome
// DevTools Protocol and Node's built-in WebSocket/fetch.
//
// Prerequisites:
//   - a running backend with an active demo account (defaults match
//     `cargo demo`: demo@example.com / Correct-Horse-Battery-Staple-77! with a
//     selected device and at least one alarm)
//   - chromium/chrome available on PATH or via UNTAMO_CHROME
//
// Usage:
//   UNTAMO_E2E_SERVER=http://127.0.0.1:3001 node web/e2e-smoke.mjs
//   UNTAMO_E2E_SERVER=http://127.0.0.1:3001 UNTAMO_E2E_FORCE_JSON=1 \
//     node web/e2e-smoke.mjs

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const SERVER = (process.env.UNTAMO_E2E_SERVER ?? 'http://127.0.0.1:3001').replace(/\/+$/, '');
const EMAIL = process.env.UNTAMO_E2E_EMAIL ?? 'demo@example.com';
const PASSWORD = process.env.UNTAMO_E2E_PASSWORD ?? 'Correct-Horse-Battery-Staple-77!';
const CHROME = process.env.UNTAMO_CHROME ?? 'chromium';
const FORCE_JSON = /^(1|true|yes)$/i.test(process.env.UNTAMO_E2E_FORCE_JSON ?? '');
const RUN_ID = Date.now().toString(36).slice(-5);
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function findChrome() {
    for (const candidate of [CHROME, 'chromium', 'chromium-browser', 'google-chrome', 'google-chrome-stable']) {
        try {
            const result = spawn(candidate, ['--version'], { stdio: 'ignore' });
            result.unref();
            return candidate;
        } catch {
            // try next candidate
        }
    }
    return CHROME;
}

const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'untamo-e2e-'));
const chrome = spawn(
    findChrome(),
    [
        '--headless=new',
        '--no-sandbox',
        '--disable-setuid-sandbox',
        '--disable-gpu',
        '--disable-dev-shm-usage',
        '--remote-debugging-port=0',
        `--user-data-dir=${userDataDir}`,
        'about:blank',
    ],
    { stdio: 'ignore' },
);

let ws;
let nextId = 1;
const pending = new Map();
const exceptions = [];
const networkResponses = new Map();
const networkRequests = new Map();
const completedRequests = new Map();
let wsHandshakeSeen = false;
let wsFrameSentSeen = false;
let wsProtocol = null;

function send(method, params = {}) {
    const id = nextId++;
    ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        setTimeout(() => {
            if (pending.delete(id)) {
                reject(new Error(`CDP timeout: ${method}`));
            }
        }, 15000);
    });
}

async function evaluate(expression) {
    const result = await send('Runtime.evaluate', {
        expression,
        awaitPromise: true,
        returnByValue: true,
    });
    if (result.exceptionDetails) {
        const details = result.exceptionDetails;
        const message = details.exception?.description ?? details.text ?? 'page exception';
        throw new Error(`page exception: ${message}`);
    }
    return result.result?.value;
}

async function waitFor(expression, label, timeoutMs = 15000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
        if (await evaluate(expression)) {
            return;
        }
        await delay(100);
    }
    throw new Error(`timed out waiting for ${label}`);
}

async function waitForFile(file, timeoutMs = 15000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
        if (fs.existsSync(file)) {
            const text = fs.readFileSync(file, 'utf8').trim();
            if (text) return text;
        }
        await delay(50);
    }
    throw new Error(`timed out waiting for ${file}`);
}

async function waitForCondition(predicate, label, timeoutMs = 10000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
        if (predicate()) return;
        await delay(100);
    }
    throw new Error(`timed out waiting for ${label}`);
}

function headerValue(headers, name) {
    if (!headers) return null;
    const key = Object.keys(headers).find((candidate) => candidate.toLowerCase() === name.toLowerCase());
    return key ? String(headers[key]) : null;
}

function responseContentType(response) {
    return String(response.mimeType ?? headerValue(response.headers, 'content-type') ?? '').toLowerCase();
}

function completedRequestCount(method, pathname) {
    return completedRequests.get(`${method} ${pathname}`) ?? 0;
}

async function waitForCompletedRequest(method, pathname, previousCount, label) {
    await waitForCondition(
        () => completedRequestCount(method, pathname) > previousCount,
        label,
    );
}

async function apiRequest(method, pathname, token, body) {
    const headers = { Accept: 'application/json' };
    if (token) headers.token = token;
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    const response = await fetch(`${SERVER}${pathname}`, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await response.text();
    let parsed = null;
    try {
        parsed = text ? JSON.parse(text) : null;
    } catch {
        parsed = text;
    }
    if (!response.ok) {
        throw new Error(`${method} ${pathname} -> ${response.status}: ${text}`);
    }
    return parsed;
}

async function setInputValue(selector, value) {
    await evaluate(`(() => {
        const input = document.querySelector(${JSON.stringify(selector)});
        if (!input) throw new Error('input not found: ' + ${JSON.stringify(selector)});
        const prototype = input instanceof HTMLTextAreaElement
            ? HTMLTextAreaElement.prototype
            : HTMLInputElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(prototype, 'value').set;
        setter.call(input, ${JSON.stringify(value)});
        input.dispatchEvent(new Event('input', { bubbles: true }));
        return true;
    })()`);
}

async function clickButtonByText(text, scope = 'body') {
    await evaluate(`(() => {
        const root = document.querySelector(${JSON.stringify(scope)});
        if (!root) throw new Error('scope not found: ' + ${JSON.stringify(scope)});
        const button = [...root.querySelectorAll('button')]
            .find((el) => el.textContent.trim() === ${JSON.stringify(text)});
        if (!button) throw new Error('button not found: ' + ${JSON.stringify(text)});
        if (button.disabled) throw new Error('button disabled: ' + ${JSON.stringify(text)});
        button.click();
        return true;
    })()`);
}

async function pressEscape() {
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
}

async function waitForDialogContaining(text, label = `${text} dialog`) {
    await waitFor(
        `(() => { const d = document.querySelector('[role="dialog"]'); return !!d && d.textContent.includes(${JSON.stringify(text)}); })()`,
        label,
    );
}

async function waitForNoDialog(label = 'dialog close') {
    await waitFor(`!document.querySelector('[role="dialog"]')`, label);
}

async function main() {
    const activePort = path.join(userDataDir, 'DevToolsActivePort');
    const lines = (await waitForFile(activePort)).split('\n');
    const port = lines[0].trim();
    const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const target = targets.find((item) => item.type === 'page');
    if (!target) throw new Error('no Chrome page target');

    ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
        ws.addEventListener('open', resolve, { once: true });
        ws.addEventListener('error', reject, { once: true });
    });
    ws.addEventListener('message', (event) => {
        const message = JSON.parse(String(event.data));
        if (message.id && pending.has(message.id)) {
            const entry = pending.get(message.id);
            pending.delete(message.id);
            if (message.error) entry.reject(new Error(message.error.message));
            else entry.resolve(message.result ?? {});
        } else if (message.method === 'Runtime.exceptionThrown') {
            exceptions.push(message.params?.exceptionDetails?.text ?? 'page exception');
        } else if (message.method === 'Network.requestWillBeSent') {
            const request = message.params?.request;
            if (request?.url?.startsWith(SERVER)) {
                const pathname = new URL(request.url).pathname;
                networkRequests.set(message.params.requestId, { method: request.method, pathname });
            }
        } else if (message.method === 'Network.responseReceived') {
            const response = message.params?.response;
            if (response?.url?.startsWith(SERVER)) {
                const pathname = new URL(response.url).pathname;
                networkResponses.set(pathname, response);
                const request = networkRequests.get(message.params.requestId);
                if (request) {
                    const key = `${request.method} ${request.pathname}`;
                    completedRequests.set(key, (completedRequests.get(key) ?? 0) + 1);
                }
            }
        } else if (message.method === 'Network.webSocketHandshakeResponseReceived') {
            const response = message.params?.response;
            wsHandshakeSeen = true;
            wsProtocol = headerValue(response?.headers, 'sec-websocket-protocol');
        } else if (message.method === 'Network.webSocketFrameSent') {
            if (!wsFrameSentSeen && message.params?.response?.payloadData) {
                wsFrameSentSeen = true;
            }
        }
    });

    await send('Page.enable');
    await send('Runtime.enable');
    await send('Network.enable');
    if (FORCE_JSON) {
        await send('Page.addScriptToEvaluateOnNewDocument', {
            source: `try { localStorage.setItem('untamo-force-json', '1'); } catch {}`,
        });
    }
    await send('Page.navigate', { url: `${SERVER}/login` });
    await waitFor(`!!document.querySelector('#email')`, 'login form');

    // Fill and submit login using native setters so Leptos input handlers run.
    await evaluate(`(() => {
        const setValue = (selector, value) => {
            const input = document.querySelector(selector);
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            setter.call(input, value);
            input.dispatchEvent(new Event('input', { bubbles: true }));
        };
        setValue('#email', ${JSON.stringify(EMAIL)});
        setValue('#password', ${JSON.stringify(PASSWORD)});
        return true;
    })()`);
    await waitFor(`!document.querySelector('#submit').disabled`, 'enabled login submit');
    await evaluate(`document.querySelector('#submit').click()`);

    await waitFor(
        `location.pathname === '/alarms' || location.pathname === '/welcome'`,
        'login result route',
        20000,
    );
    if ((await evaluate(`location.pathname`)) === '/welcome') {
        await evaluate(`document.querySelector('button[aria-expanded]').click()`);
        await waitFor(`!!document.querySelector('[role="menuitem"]')`, 'device menu');
        await evaluate(`document.querySelector('[role="menuitem"]').click()`);
    }
    await waitFor(
        `location.pathname === '/alarms' && !!document.querySelector('[id^="alarmCardContainer"]')`,
        'alarm list after login',
        20000,
    );
    const alarmCount = await evaluate(`document.querySelectorAll('[id^="alarmCardContainer"]').length`);
    if (alarmCount < 1) throw new Error('expected at least one alarm card');

    // Verify the negotiated REST and WebSocket wire format.
    try {
        await waitForCondition(
            () =>
                networkResponses.has('/login')
                && networkResponses.has('/api/update')
                && wsHandshakeSeen
                && wsFrameSentSeen,
            'wire negotiation responses',
        );
    } catch (error) {
        throw new Error(
            `${error.message} (responses=${[...networkResponses.keys()].join(',')}, ws=${wsHandshakeSeen}, paired=${wsFrameSentSeen})`,
        );
    }
    const expectedContentType = FORCE_JSON ? 'application/json' : 'application/cbor';
    for (const pathname of ['/login', '/api/update']) {
        const contentType = responseContentType(networkResponses.get(pathname));
        if (!contentType.includes(expectedContentType)) {
            throw new Error(`${pathname} expected ${expectedContentType}, got ${contentType || 'none'}`);
        }
    }
    if (FORCE_JSON) {
        if (wsProtocol) {
            throw new Error(`forced JSON expected no WebSocket subprotocol, got ${wsProtocol}`);
        }
    } else if (wsProtocol !== 'untamo.cbor') {
        throw new Error(`expected untamo.cbor WebSocket subprotocol, got ${wsProtocol || 'none'}`);
    }

    // Remote alarm changes arrive over the action WebSocket and update the
    // visible list without a reload (CBOR and JSON fallback).
    const apiToken = (await apiRequest('POST', '/login', null, { email: EMAIL, password: PASSWORD })).token;
    const apiUpdate = await apiRequest('GET', '/api/update', apiToken);
    if (!apiUpdate.devices.length) throw new Error('expected a device for remote sync alarm');
    const remoteLabel = `E2E remote alarm ${RUN_ID}`;
    const remoteLabelEdited = `${remoteLabel} edited`;
    const remoteNow = Date.now();
    const remoteAlarm = await apiRequest('POST', '/api/alarm', apiToken, {
        id: '',
        occurrence: 'once',
        time: [6, 15],
        weekdays: 0,
        date: [2099, 12, 31],
        label: remoteLabel,
        devices: [apiUpdate.devices[0].id],
        snooze: [0],
        tune: 'rooster',
        active: true,
        modified: remoteNow,
        fingerprint: 'e2e',
        closeTask: false,
        offline: false,
    });
    await waitFor(
        `document.body.innerText.includes(${JSON.stringify(remoteLabel)})`,
        'remote alarm added over WebSocket',
    );
    await apiRequest('PUT', `/api/alarm/${encodeURIComponent(remoteAlarm.id)}`, apiToken, {
        ...remoteAlarm,
        label: remoteLabelEdited,
        modified: remoteNow + 1,
    });
    await waitFor(
        `document.body.innerText.includes(${JSON.stringify(remoteLabelEdited)})`,
        'remote alarm edited over WebSocket',
    );
    await apiRequest('DELETE', `/api/alarm/${encodeURIComponent(remoteAlarm.id)}`, apiToken);
    await waitFor(
        `!document.body.innerText.includes(${JSON.stringify(remoteLabelEdited)})`,
        'remote alarm deleted over WebSocket',
    );

    // Tap/click toggles the action row (touch parity).
    await evaluate(`document.querySelector('[id^="alarmCardContainer"]').click()`);
    await waitFor(
        `document.querySelector('[id^="alarmCardContainer"]').classList.contains('expanded')`,
        'alarm card expansion',
    );

    // Settings modal: theme, toolbar, time format, color schemes, Escape close.
    const initialUi = await evaluate(`(() => {
        const parsed = JSON.parse(localStorage.getItem('store') ?? '{}');
        const state = parsed.state ?? {};
        return {
            colorMode: state.colorMode ?? 'light',
            navTop: state.navBarTop !== false,
            clock24: state.clock24 !== false,
        };
    })()`);
    const clickSettingsRadio = async (labelText) => {
        await evaluate(`(() => {
            const dialog = document.querySelector('[role="dialog"]');
            const label = [...dialog.querySelectorAll('label')]
                .find((el) => el.textContent.trim() === ${JSON.stringify(labelText)});
            const radio = label && label.querySelector('input[type="radio"]');
            if (!radio) throw new Error('settings radio not found: ' + ${JSON.stringify(labelText)});
            radio.click();
            return true;
        })()`);
    };
    const persistedUiState = `JSON.parse(localStorage.getItem('store') ?? '{}').state ?? {}`;
    const selectColorMode = async (labelText) => {
        const target = labelText.toLowerCase();
        const previous = await evaluate(`(${persistedUiState}).colorMode`);
        await clickSettingsRadio(labelText);
        if (previous !== target) {
            await waitForDialogContaining('Color Mode Change', 'color mode change dialog');
            await clickButtonByText('Cancel', '[role="dialog"]');
            await waitForDialogContaining('Settings', 'settings after color mode change');
        }
    };

    await evaluate(`document.querySelector('#NavBar button').click()`);
    await waitForDialogContaining('Settings', 'settings dialog');
    await waitForDialogContaining('Background sync', 'settings background sync row');
    await waitForDialogContaining('Alarm Colors', 'settings alarm colors row');

    await selectColorMode('Dark');
    await waitFor(`document.documentElement.getAttribute('data-theme') === 'dark'`, 'dark theme');
    await selectColorMode('Light');
    await waitFor(`document.documentElement.getAttribute('data-theme') === 'light'`, 'light theme');
    const initialModeLabel = initialUi.colorMode[0].toUpperCase() + initialUi.colorMode.slice(1);
    await selectColorMode(initialModeLabel);
    await waitFor(
        `(${persistedUiState}).colorMode === ${JSON.stringify(initialUi.colorMode)}`,
        'restored color mode',
    );

    await clickSettingsRadio('Bottom');
    await waitFor(`document.querySelector('#NavBar').style.bottom === '0px'`, 'bottom toolbar');
    await clickSettingsRadio('Top');
    await waitFor(`document.querySelector('#NavBar').style.top === '0px'`, 'top toolbar');
    if (!initialUi.navTop) {
        await clickSettingsRadio('Bottom');
        await waitFor(`document.querySelector('#NavBar').style.bottom === '0px'`, 'restored bottom toolbar');
    }
    await waitFor(
        `(${persistedUiState}).navBarTop === ${JSON.stringify(initialUi.navTop)}`,
        'restored toolbar position',
    );

    await clickSettingsRadio('12 h');
    await waitFor(`(${persistedUiState}).clock24 === false`, '12-hour clock');
    await clickSettingsRadio('24 h');
    await waitFor(`(${persistedUiState}).clock24 === true`, '24-hour clock');
    if (!initialUi.clock24) {
        await clickSettingsRadio('12 h');
        await waitFor(`(${persistedUiState}).clock24 === false`, 'restored 12-hour clock');
    }

    await clickButtonByText('Set Alarm Colors', '[role="dialog"]');
    await waitForDialogContaining('Set Alarm Colors', 'alarm colors dialog');
    await clickButtonByText('Save Theme', '[role="dialog"]');
    await waitForDialogContaining('Save Color Scheme', 'save color scheme dialog');
    const schemeName = `E2E-${RUN_ID}`;
    await setInputValue('[role="dialog"] input[placeholder="Scheme name"]', schemeName);
    await clickButtonByText('Save', '[role="dialog"]');
    await waitForDialogContaining('Set Alarm Colors', 'return to alarm colors');
    await clickButtonByText('Load Theme', '[role="dialog"]');
    await waitFor(
        `(() => {
            const dialog = document.querySelector('[role="dialog"]');
            return !!dialog && [...dialog.querySelectorAll('button')]
                .some((el) => el.textContent.trim() === ${JSON.stringify(schemeName)});
        })()`,
        'saved color scheme listed',
    );
    await evaluate(`(() => {
        const dialog = document.querySelector('[role="dialog"]');
        const item = [...dialog.querySelectorAll('li')]
            .find((el) => el.textContent.includes(${JSON.stringify(schemeName)}));
        const button = item && item.querySelector('button[title="Delete color scheme"]');
        if (!button) throw new Error('Delete color scheme button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `!document.body.innerText.includes(${JSON.stringify(schemeName)})`,
        'deleted color scheme removed',
    );
    await waitFor(
        `document.body.innerText.includes('Color scheme deleted')`,
        'color scheme delete toast',
    );
    await pressEscape();
    await waitForNoDialog('alarm colors close');

    await evaluate(`document.querySelector('#NavBar button').click()`);
    await waitForDialogContaining('Settings', 'settings dialog reopen');
    await pressEscape();
    await waitForNoDialog('settings dialog close');

    // User menu: About, Edit Profile, and session refresh.
    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialogContaining('User Actions', 'user menu dialog');
    await clickButtonByText('About Untamo', '[role="dialog"]');
    await waitForDialogContaining('About Untamo', 'about dialog');
    await pressEscape();
    await waitForNoDialog('about dialog close');

    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialogContaining('User Actions', 'user menu dialog');
    await clickButtonByText('Edit Profile', '[role="dialog"]');
    await waitFor(`!!document.querySelector('#edit_profile_modal')`, 'profile dialog');
    await evaluate(`(() => {
        const checkbox = [...document.querySelectorAll('#edit_profile_modal label')]
            .find((el) => el.textContent.includes('Change Password'))
            ?.querySelector('input[type="checkbox"]');
        if (!checkbox) throw new Error('Change Password checkbox not found');
        checkbox.click();
        return true;
    })()`);
    await waitFor(`!!document.querySelector('#edit-newPassword')`, 'change password fields');
    await clickButtonByText('Cancel', '#edit_profile_modal');
    await waitForNoDialog('profile dialog close');

    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialogContaining('User Actions', 'user menu dialog');
    await clickButtonByText('Check & Refresh Session', '[role="dialog"]');
    await waitForNoDialog('user menu close after refresh');
    await waitFor(`document.body.innerText.includes('Session refreshed')`, 'session refresh toast');

    // Add Alarm FAB opens the editor dialog; create and delete a temporary alarm.
    await evaluate(`document.querySelector('[aria-label="Add alarm"]').click()`);
    await waitFor(`!!document.querySelector('#add_alarm_modal')`, 'add alarm dialog');
    await evaluate(`(() => {
        const input = document.querySelector('#add_alarm_modal input[type="text"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, 'E2E smoke alarm');
        input.dispatchEvent(new Event('input', { bubbles: true }));
        return true;
    })()`);
    await evaluate(`(() => {
        const button = [...document.querySelectorAll('#add_alarm_modal button')].find((el) => el.textContent.trim() === 'Save');
        if (!button) throw new Error('Save alarm button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `!document.querySelector('#add_alarm_modal') && document.body.innerText.includes('E2E smoke alarm')`,
        'created alarm card',
    );
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm'));
        if (!card) throw new Error('created alarm card not found');
        card.click();
        return true;
    })()`);
    await waitFor(
        `(() => { const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm')); return card && card.classList.contains('expanded'); })()`,
        'created alarm expanded',
    );

    // Edit the temporary alarm label and save.
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm'));
        const button = card.querySelector('[aria-label="Edit alarm"]');
        if (!button) throw new Error('Edit alarm button not found');
        button.click();
        return true;
    })()`);
    await waitFor(`!!document.querySelector('#edit_alarm_modal')`, 'edit alarm dialog');
    await evaluate(`(() => {
        const input = document.querySelector('#edit_alarm_modal input[type="text"]');
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, 'E2E smoke alarm edited');
        input.dispatchEvent(new Event('input', { bubbles: true }));
        return true;
    })()`);
    await evaluate(`(() => {
        const button = [...document.querySelectorAll('#edit_alarm_modal button')].find((el) => el.textContent.trim() === 'Save');
        if (!button) throw new Error('Save edited alarm button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `!document.querySelector('#edit_alarm_modal') && document.body.innerText.includes('E2E smoke alarm edited')`,
        'edited alarm card',
    );

    // Expand the edited card if needed, toggle it inactive, then delete it.
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm edited'));
        if (!card) throw new Error('edited alarm card not found');
        if (!card.classList.contains('expanded')) card.click();
        return true;
    })()`);
    await waitFor(
        `(() => { const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm edited')); return card && card.classList.contains('expanded'); })()`,
        'edited alarm expanded',
    );
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm edited'));
        const toggle = card.querySelector('input[type="checkbox"].toggle');
        if (!toggle) throw new Error('Active alarm toggle not found');
        toggle.click();
        return true;
    })()`);
    await waitFor(
        `(() => { const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm edited')); const toggle = card && card.querySelector('input[type="checkbox"].toggle'); return toggle && !toggle.checked; })()`,
        'edited alarm toggled inactive',
    );
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm edited'));
        const button = card.querySelector('[aria-label="Delete alarm"]');
        if (!button) throw new Error('Delete alarm button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `(() => { const d = document.querySelector('[role="dialog"]'); return d && d.textContent.includes('Are you sure?'); })()`,
        'delete alarm confirm',
    );
    await evaluate(`(() => {
        const button = [...document.querySelectorAll('[role="dialog"] button')].find((el) => el.textContent.trim() === 'OK');
        if (!button) throw new Error('Delete alarm confirm button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `!document.body.innerText.includes('E2E smoke alarm edited')`,
        'edited alarm deleted',
    );

    // Edit Alarm opens from the expanded card action row.
    await evaluate(`document.querySelector('[aria-label="Edit alarm"]').click()`);
    await waitFor(`!!document.querySelector('#edit_alarm_modal')`, 'edit alarm dialog');
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await waitFor(`!document.querySelector('#edit_alarm_modal')`, 'edit alarm dialog close');

    // Devices: QR pairing modal and temporary device add/edit/delete.
    const openDevices = async () => {
        await evaluate(`(() => {
            const link = [...document.querySelectorAll('#NavBar a')].find((el) => el.textContent.trim() === 'Devices');
            if (!link) throw new Error('Devices nav link not found');
            link.click();
            return true;
        })()`);
        await waitForDialogContaining('Device Options', 'device options dialog');
    };
    await openDevices();
    await clickButtonByText('Pair a device (QR code)', '[role="dialog"]');
    await waitForDialogContaining('Scan QR code', 'qr pairing dialog');
    await waitFor(
        `(() => { const textarea = document.querySelector('[role="dialog"] textarea'); return !!textarea && textarea.value.length > 0; })()`,
        'qr pairing payload',
    );
    await pressEscape();
    await waitForNoDialog('qr pairing close');

    const deviceName = `E2E device ${RUN_ID}`;
    const deviceNameEdited = `${deviceName} edited`;
    await openDevices();
    await evaluate(`document.querySelector('#add-device-button').click()`);
    await waitForDialogContaining('Insert Device Name', 'add device dialog');
    await setInputValue('[role="dialog"] input[placeholder="Device name"]', deviceName);
    await clickButtonByText('Add', '[role="dialog"]');
    await waitForNoDialog('add device close');
    await waitFor(
        `(() => {
            const state = JSON.parse(localStorage.getItem('store') ?? '{}').state ?? {};
            return (state.devices ?? []).some((device) => device.deviceName === ${JSON.stringify(deviceName)});
        })()`,
        'added device in store',
    );

    await openDevices();
    await waitForDialogContaining(deviceName, 'added device listed');
    await evaluate(`(() => {
        const row = [...document.querySelectorAll('[role="dialog"] tr')]
            .find((el) => el.textContent.includes(${JSON.stringify(deviceName)}));
        const button = row && row.querySelector('button[title="Edit device"]');
        if (!button) throw new Error('Edit device button not found');
        button.click();
        return true;
    })()`);
    await waitForDialogContaining('Edit Device', 'edit device dialog');
    await setInputValue('[role="dialog"] input[placeholder="Device name"]', deviceNameEdited);
    await waitFor(
        `(() => {
            const button = [...document.querySelectorAll('[role="dialog"] button')]
                .find((el) => el.textContent.trim() === 'Edit');
            return !!button && !button.disabled;
        })()`,
        'enabled edit device button',
    );
    await clickButtonByText('Edit', '[role="dialog"]');
    await waitForNoDialog('edit device close');

    await openDevices();
    await waitForDialogContaining(deviceNameEdited, 'edited device listed');
    await evaluate(`(() => {
        const row = [...document.querySelectorAll('[role="dialog"] tr')]
            .find((el) => el.textContent.includes(${JSON.stringify(deviceNameEdited)}));
        const button = row && row.querySelector('button[title="Delete device"]');
        if (!button) throw new Error('Delete device button not found');
        button.click();
        return true;
    })()`);
    await waitFor(`!!document.querySelector('#DeviceDeletePopUp')`, 'delete device confirm');
    await clickButtonByText('Delete', '#DeviceDeletePopUp');
    await waitForNoDialog('delete device close');
    await openDevices();
    await waitFor(
        `(() => {
            const dialog = document.querySelector('[role="dialog"]');
            return !!dialog && dialog.textContent.includes('Device Options')
                && !dialog.textContent.includes(${JSON.stringify(deviceNameEdited)});
        })()`,
        'deleted device removed',
    );
    await pressEscape();
    await waitForNoDialog('device options close');

    // Stopwatch: start, lap, stop, reset.
    await evaluate(`(() => {
        const link = [...document.querySelectorAll('#NavBar a')].find((el) => el.textContent.trim() === 'Stopwatch');
        if (!link) throw new Error('Stopwatch nav link not found');
        link.click();
        return true;
    })()`);
    await waitFor(
        `location.pathname === '/stopwatch' && !!document.querySelector('.stopwatch-face')`,
        'stopwatch page',
    );
    await waitFor(`document.querySelector('.stopwatch-face').textContent.trim() === '00:00.00'`, 'reset stopwatch');
    await clickButtonByText('Start', '#App-Container');
    await waitFor(
        `[...document.querySelectorAll('#App-Container button')].some((el) => el.textContent.trim() === 'Stop')`,
        'stopwatch running',
    );
    await waitFor(`document.querySelector('.stopwatch-face').textContent.trim() !== '00:00.00'`, 'stopwatch advancing');
    await clickButtonByText('Lap', '#App-Container');
    await waitFor(`document.body.innerText.includes('Lap 1')`, 'stopwatch lap');
    await clickButtonByText('Stop', '#App-Container');
    await clickButtonByText('Reset', '#App-Container');
    await waitFor(
        `document.querySelector('.stopwatch-face').textContent.trim() === '00:00.00' && !document.body.innerText.includes('Lap 1')`,
        'stopwatch reset',
    );

    // Timers: create a countdown timer, pause, resume, and delete it.
    await evaluate(`(() => {
        const link = [...document.querySelectorAll('#NavBar a')].find((el) => el.textContent.trim() === 'Timers');
        if (!link) throw new Error('Timers nav link not found');
        link.click();
        return true;
    })()`);
    await waitFor(`location.pathname === '/timers' && document.body.innerText.includes('Timers')`, 'timers page');
    const timerTitle = `E2E timer ${RUN_ID}`;
    await setInputValue('input[placeholder="Timer title (optional)"]', timerTitle);
    await evaluate(`(() => {
        const label = [...document.querySelectorAll('span')]
            .find((el) => el.textContent.trim() === 'Seconds');
        const root = label && label.parentElement;
        const plus = root && root.querySelector('button[aria-label="Increase"]');
        if (!plus) throw new Error('Seconds increment button not found');
        for (let i = 0; i < 20; i++) plus.click();
        return true;
    })()`);
    await waitFor(
        `(() => {
            const label = [...document.querySelectorAll('span')]
                .find((el) => el.textContent.trim() === 'Seconds');
            const root = label && label.parentElement;
            return !!root && [...root.querySelectorAll('button')].some((el) => el.textContent.trim() === '20');
        })()`,
        'timer seconds set',
    );
    await evaluate(`(() => {
        const checkbox = document.querySelector('#App-Container input[type="checkbox"]');
        if (checkbox && !checkbox.checked) checkbox.click();
        return true;
    })()`);
    await waitFor(
        `(() => {
            const button = [...document.querySelectorAll('#App-Container button')]
                .find((el) => el.textContent.trim() === 'Start Timer');
            return !!button && !button.disabled;
        })()`,
        'enabled start timer button',
    );
    await clickButtonByText('Start Timer', '#App-Container');
    await waitFor(
        `(() => {
            const card = [...document.querySelectorAll('#App-Container .card')]
                .find((el) => el.textContent.includes(${JSON.stringify(timerTitle)}));
            return !!card && card.textContent.includes('remaining');
        })()`,
        'running timer card',
    );
    const timerId = await evaluate(`(() => {
        const state = JSON.parse(localStorage.getItem('store') ?? '{}').state ?? {};
        const timer = (state.timers ?? []).find((item) => item.title === ${JSON.stringify(timerTitle)});
        return timer?.id ?? '';
    })()`);
    if (!timerId) throw new Error('timer id not found in store');
    const timerPath = `/api/timer/${encodeURIComponent(timerId)}`;

    const pauseBefore = completedRequestCount('PUT', timerPath);
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('#App-Container .card')]
            .find((el) => el.textContent.includes(${JSON.stringify(timerTitle)}));
        const button = card && [...card.querySelectorAll('button')]
            .find((el) => el.textContent.trim() === 'Pause');
        if (!button) throw new Error('Pause timer button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `(() => {
            const card = [...document.querySelectorAll('#App-Container .card')]
                .find((el) => el.textContent.includes(${JSON.stringify(timerTitle)}));
            return !!card && card.textContent.includes('Paused');
        })()`,
        'paused timer card',
    );
    await waitForCompletedRequest('PUT', timerPath, pauseBefore, 'paused timer saved');

    const resumeBefore = completedRequestCount('PUT', timerPath);
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('#App-Container .card')]
            .find((el) => el.textContent.includes(${JSON.stringify(timerTitle)}));
        const button = card && [...card.querySelectorAll('button')]
            .find((el) => el.textContent.trim() === 'Resume');
        if (!button) throw new Error('Resume timer button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `(() => {
            const card = [...document.querySelectorAll('#App-Container .card')]
                .find((el) => el.textContent.includes(${JSON.stringify(timerTitle)}));
            return !!card && card.textContent.includes('remaining');
        })()`,
        'resumed timer card',
    );
    await waitForCompletedRequest('PUT', timerPath, resumeBefore, 'resumed timer saved');

    const deleteBefore = completedRequestCount('DELETE', timerPath);
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('#App-Container .card')]
            .find((el) => el.textContent.includes(${JSON.stringify(timerTitle)}));
        const button = card && [...card.querySelectorAll('button')]
            .find((el) => el.textContent.trim() === 'Delete');
        if (!button) throw new Error('Delete timer button not found');
        button.click();
        return true;
    })()`);
    await waitFor(
        `!document.body.innerText.includes(${JSON.stringify(timerTitle)})`,
        'timer deleted',
    );
    await waitForCompletedRequest('DELETE', timerPath, deleteBefore, 'timer delete saved');

    // Logout from the user menu clears the browser session.
    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialogContaining('User Actions', 'user menu dialog');
    await evaluate(`document.querySelector('#logout-button').click()`);
    await waitFor(
        `location.pathname === '/login'
            && !!document.querySelector('#email')
            && !(JSON.parse(localStorage.getItem('store') ?? '{}').state?.token)`,
        'logout returns to login',
        20000,
    );

    // Service worker: shell is controlled, sensitive/admin responses are not
    // cached, and the app shell remains available when the network is offline.
    await waitFor(
        `!!navigator.serviceWorker && !!navigator.serviceWorker.controller`,
        'service worker controller',
        20000,
    );
    await evaluate(`fetch('/admin/users').then((response) => response.status)`);
    await delay(200);
    const swState = await evaluate(`(async () => {
        const names = await caches.keys();
        const shellName = names.find((name) => name.startsWith('untamo-shell-')) ?? '';
        const shellKeys = shellName
            ? (await (await caches.open(shellName)).keys()).map((request) => new URL(request.url).pathname)
            : [];
        return { names, shellName, shellKeys };
    })()`);
    if (!swState.shellName) throw new Error('service worker shell cache missing');
    if (!swState.shellKeys.includes('/index.html')) {
        throw new Error(`service worker shell cache missing index.html: ${JSON.stringify(swState.shellKeys)}`);
    }
    const forbiddenCachePaths = swState.shellKeys.filter(
        (value) => value.startsWith('/admin/') || value.startsWith('/api/') || value === '/sw.js',
    );
    if (forbiddenCachePaths.length > 0) {
        throw new Error(`sensitive paths cached by service worker: ${forbiddenCachePaths.join(', ')}`);
    }
    await send('Network.enable');
    await send('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    await send('Page.reload', { ignoreCache: true });
    await waitFor(`!!document.querySelector('#email')`, 'offline service-worker app shell', 20000);
    await send('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });

    if (exceptions.length > 0) {
        throw new Error(`uncaught page exceptions: ${exceptions.join('; ')}`);
    }
    console.log(
        `E2E smoke passed against ${SERVER} (${alarmCount} alarm cards, ${FORCE_JSON ? 'forced JSON' : 'CBOR'} wire)`,
    );
}

try {
    await main();
    process.exitCode = 0;
} catch (error) {
    console.error(`E2E smoke failed: ${error.message}`);
    if (ws) {
        try {
            console.error('url:', await evaluate('location.href'));
            console.error('text:', await evaluate('document.body?.innerText?.slice(0, 500)'));
            console.error('store:', await evaluate(`localStorage.getItem('store')?.slice(0, 300)`));
        } catch {}
    }
    process.exitCode = 1;
} finally {
    try {
        ws?.close();
    } catch {}
    chrome.kill('SIGTERM');
    try {
        fs.rmSync(userDataDir, { recursive: true, force: true });
    } catch {}
}
