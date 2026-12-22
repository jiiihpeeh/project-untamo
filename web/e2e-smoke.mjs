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

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const SERVER = (process.env.UNTAMO_E2E_SERVER ?? 'http://127.0.0.1:3001').replace(/\/+$/, '');
const EMAIL = process.env.UNTAMO_E2E_EMAIL ?? 'demo@example.com';
const PASSWORD = process.env.UNTAMO_E2E_PASSWORD ?? 'Correct-Horse-Battery-Staple-77!';
const CHROME = process.env.UNTAMO_CHROME ?? 'chromium';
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
        throw new Error(`page exception: ${result.exceptionDetails.text}`);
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
        }
    });

    await send('Page.enable');
    await send('Runtime.enable');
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

    // Tap/click toggles the action row (touch parity).
    await evaluate(`document.querySelector('[id^="alarmCardContainer"]').click()`);
    await waitFor(
        `document.querySelector('[id^="alarmCardContainer"]').classList.contains('expanded')`,
        'alarm card expansion',
    );

    // Settings modal opens from the navbar logo and closes with Escape.
    await evaluate(`document.querySelector('#NavBar button').click()`);
    await waitFor(
        `(() => { const d = document.querySelector('[role="dialog"]'); return d && d.textContent.includes('Settings'); })()`,
        'settings dialog',
    );
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await waitFor(`!document.querySelector('[role="dialog"]')`, 'settings dialog close');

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
    await evaluate(`(() => {
        const card = [...document.querySelectorAll('[id^="alarmCardContainer"]')].find((el) => el.textContent.includes('E2E smoke alarm'));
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
        `!document.body.innerText.includes('E2E smoke alarm')`,
        'created alarm deleted',
    );

    // Edit Alarm opens from the expanded card action row.
    await evaluate(`document.querySelector('[aria-label="Edit alarm"]').click()`);
    await waitFor(`!!document.querySelector('#edit_alarm_modal')`, 'edit alarm dialog');
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await waitFor(`!document.querySelector('#edit_alarm_modal')`, 'edit alarm dialog close');

    // Devices nav opens Device Options; Stopwatch/Timers routes render.
    await evaluate(`(() => {
        const link = [...document.querySelectorAll('#NavBar a')].find((el) => el.textContent.trim() === 'Devices');
        if (!link) throw new Error('Devices nav link not found');
        link.click();
        return true;
    })()`);
    await waitFor(
        `(() => { const d = document.querySelector('[role="dialog"]'); return d && d.textContent.includes('Device Options'); })()`,
        'device options dialog',
    );
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await waitFor(`!document.querySelector('[role="dialog"]')`, 'device options close');

    await evaluate(`(() => {
        const link = [...document.querySelectorAll('#NavBar a')].find((el) => el.textContent.trim() === 'Stopwatch');
        if (!link) throw new Error('Stopwatch nav link not found');
        link.click();
        return true;
    })()`);
    await waitFor(`location.pathname === '/stopwatch' && document.body.innerText.includes('Stopwatch')`, 'stopwatch page');
    await evaluate(`(() => {
        const link = [...document.querySelectorAll('#NavBar a')].find((el) => el.textContent.trim() === 'Timers');
        if (!link) throw new Error('Timers nav link not found');
        link.click();
        return true;
    })()`);
    await waitFor(`location.pathname === '/timers' && document.body.innerText.includes('Timers')`, 'timers page');

    if (exceptions.length > 0) {
        throw new Error(`uncaught page exceptions: ${exceptions.join('; ')}`);
    }
    console.log(`E2E smoke passed against ${SERVER} (${alarmCount} alarm cards)`);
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
