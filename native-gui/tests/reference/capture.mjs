// Captures reference screenshots of the current Leptos web frontend for visual
// comparison with the legacy TypeScript baseline and native egui snapshots.
//
// Prerequisites:
//   - backend serving the Leptos build on UNTAMO_REF_SERVER (default
//     http://127.0.0.1:3002), seeded with demo@example.com /
//     Correct-Horse-Battery-Staple-77!, devices Desktop + Phone, and two Once
//     alarms:
//       Morning alarm 07:30 on 2099-01-01 (Desktop)
//       Evening alarm 19:10 on 2099-01-02 (Desktop)
//   - Chrome/Chromium on PATH or via UNTAMO_CHROME
//
// No npm dependencies are required (Node 22+ built-in fetch/WebSocket + CDP).
// Captures are written to native-gui/tests/reference/leptos/ by default
// (override with UNTAMO_REF_OUT). The legacy TypeScript baseline PNGs and
// manifest in the parent directory are left untouched.
//
// Run from the repository root:
//   UNTAMO_REF_SERVER=http://127.0.0.1:3002 node native-gui/tests/reference/capture.mjs

import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.resolve(process.env.UNTAMO_REF_OUT ?? path.join(SCRIPT_DIR, 'leptos'));
const SERVER_URL = (process.env.UNTAMO_REF_SERVER ?? 'http://127.0.0.1:3002').replace(/\/+$/, '');
const FRONT_URL = (process.env.UNTAMO_REF_FRONT ?? SERVER_URL).replace(/\/+$/, '');
const EMAIL = process.env.UNTAMO_REF_EMAIL ?? 'demo@example.com';
const PASSWORD = process.env.UNTAMO_REF_PASSWORD ?? 'Correct-Horse-Battery-Staple-77!';
const CHROME = process.env.UNTAMO_CHROME ?? 'google-chrome';

const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function findChrome() {
    const candidates = [
        CHROME,
        'google-chrome',
        'google-chrome-stable',
        'chromium',
        'chromium-browser',
    ];
    for (const candidate of new Set(candidates.filter(Boolean))) {
        const result = spawnSync(candidate, ['--version'], { stdio: 'ignore' });
        if (result.status === 0) {
            return candidate;
        }
    }
    throw new Error('Chrome/Chromium not found; install one or set UNTAMO_CHROME');
}

const captured = [];
let ws;
let chrome;
let nextId = 1;
const pending = new Map();
const eventWaiters = new Map();
const exceptions = [];
const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'untamo-ref-'));

function send(method, params = {}, timeoutMs = 20000) {
    const id = nextId++;
    ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
            if (pending.delete(id)) {
                reject(new Error(`CDP timeout: ${method}`));
            }
        }, timeoutMs);
        pending.set(id, {
            resolve: (value) => {
                clearTimeout(timer);
                resolve(value);
            },
            reject: (error) => {
                clearTimeout(timer);
                reject(error);
            },
        });
    });
}

function waitEvent(method, timeoutMs = 20000) {
    return new Promise((resolve, reject) => {
        const waiters = eventWaiters.get(method) ?? [];
        const onEvent = (params) => {
            clearTimeout(timer);
            resolve(params);
        };
        const timer = setTimeout(() => {
            const current = eventWaiters.get(method) ?? [];
            const remaining = current.filter((item) => item !== onEvent);
            if (remaining.length > 0) {
                eventWaiters.set(method, remaining);
            } else {
                eventWaiters.delete(method);
            }
            reject(new Error(`CDP event timeout: ${method}`));
        }, timeoutMs);
        waiters.push(onEvent);
        eventWaiters.set(method, waiters);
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
    let lastError;
    while (Date.now() < deadline) {
        try {
            if (await evaluate(expression)) {
                return;
            }
        } catch (error) {
            lastError = error;
        }
        await delay(100);
    }
    const suffix = lastError ? `: ${lastError.message}` : '';
    throw new Error(`timed out waiting for ${label}${suffix}`);
}

async function waitForFile(file, timeoutMs = 15000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
        if (fs.existsSync(file)) {
            const text = fs.readFileSync(file, 'utf8').trim();
            if (text) {
                return text;
            }
        }
        await delay(50);
    }
    throw new Error(`timed out waiting for ${file}`);
}

async function navigate(url) {
    const loaded = waitEvent('Page.loadEventFired');
    await send('Page.navigate', { url });
    await loaded;
}

async function reload() {
    const loaded = waitEvent('Page.loadEventFired');
    await send('Page.reload', { ignoreCache: true });
    await loaded;
}

async function setViewport(width, height) {
    await send('Emulation.setDeviceMetricsOverride', {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
    });
}

async function setColorScheme(theme) {
    await send('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-color-scheme', value: theme }],
    });
}

async function addInitScript(source) {
    const result = await send('Page.addScriptToEvaluateOnNewDocument', { source });
    return result.identifier;
}

async function removeInitScript(identifier) {
    await send('Page.removeScriptToEvaluateOnNewDocument', { identifier });
}

async function reloadWithTheme(theme) {
    await setColorScheme(theme);
    const identifier = await addInitScript(
        `try { localStorage.setItem('ui-theme', ${JSON.stringify(theme)}); } catch {}`,
    );
    await reload();
    await removeInitScript(identifier);
}

async function pressEscape() {
    await send('Input.dispatchKeyEvent', {
        type: 'keyDown',
        key: 'Escape',
        code: 'Escape',
        windowsVirtualKeyCode: 27,
    });
    await send('Input.dispatchKeyEvent', {
        type: 'keyUp',
        key: 'Escape',
        code: 'Escape',
        windowsVirtualKeyCode: 27,
    });
}

async function clickText(selector, text) {
    await evaluate(`(() => {
        const element = [...document.querySelectorAll(${JSON.stringify(selector)})]
            .find((item) => item.textContent.trim() === ${JSON.stringify(text)});
        if (!element) {
            throw new Error('element not found: ${selector} ${text}');
        }
        element.click();
        return true;
    })()`);
}

async function waitForDialog(text) {
    await waitFor(
        `(() => {
            const dialog = document.querySelector('[role="dialog"]');
            return dialog && dialog.textContent.includes(${JSON.stringify(text)});
        })()`,
        `${text} dialog`,
    );
}

async function waitForNoDialog() {
    await waitFor(`!document.querySelector('[role="dialog"]')`, 'dialog close');
}

async function waitForAlarms(theme) {
    await waitFor(
        `!!document.querySelector('[id^="alarmCardContainer"]')`,
        'alarm cards',
        20000,
    );
    await waitFor(
        `document.documentElement.getAttribute('data-theme') === ${JSON.stringify(theme)}`,
        `${theme} theme`,
        5000,
    );
    await waitFor(`document.querySelectorAll('.toast .alert').length === 0`, 'toasts cleared', 9000);
    await delay(300);
}

async function shot(name, { theme, width, height, state }) {
    await setViewport(width, height);
    await evaluate(
        `document.fonts && document.fonts.ready ? document.fonts.ready.then(() => true) : true`,
    );
    await evaluate(`window.scrollTo(0, 0); true`);
    await delay(450);
    const { data } = await send('Page.captureScreenshot', { format: 'png', fromSurface: true });
    const file = path.join(OUT_DIR, `${name}.png`);
    fs.writeFileSync(file, Buffer.from(data, 'base64'));
    captured.push({ name, file: `${name}.png`, width, height, theme, state });
}

async function main() {
    fs.mkdirSync(OUT_DIR, { recursive: true });

    chrome = spawn(
        findChrome(),
        [
            '--headless=new',
            '--no-sandbox',
            '--disable-setuid-sandbox',
            '--disable-gpu',
            '--disable-dev-shm-usage',
            '--force-color-profile=srgb',
            '--remote-debugging-port=0',
            `--user-data-dir=${userDataDir}`,
            'about:blank',
        ],
        { stdio: 'ignore' },
    );

    const activePort = path.join(userDataDir, 'DevToolsActivePort');
    const lines = (await waitForFile(activePort)).split('\n');
    const port = lines[0].trim();
    const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const target = targets.find((item) => item.type === 'page');
    if (!target) {
        throw new Error('no Chrome page target');
    }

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
            if (message.error) {
                entry.reject(new Error(message.error.message));
            } else {
                entry.resolve(message.result ?? {});
            }
            return;
        }
        if (message.method === 'Runtime.exceptionThrown') {
            exceptions.push(message.params?.exceptionDetails?.text ?? 'page exception');
        }
        const waiters = eventWaiters.get(message.method);
        if (waiters) {
            eventWaiters.delete(message.method);
            for (const waiter of waiters) {
                waiter(message.params ?? {});
            }
        }
    });

    await send('Page.enable');
    await send('Runtime.enable');
    await send('Network.enable');
    await send('Network.setBypassServiceWorker', { bypass: true });
    await addInitScript(`
        document.addEventListener('DOMContentLoaded', () => {
            const style = document.createElement('style');
            style.textContent =
                '*, *::before, *::after { animation: none !important; transition: none !important; caret-color: transparent !important; }';
            document.head.appendChild(style);
        });
    `);

    // Login page (light desktop) and login flow to obtain an authenticated session.
    await setViewport(900, 700);
    await setColorScheme('light');
    await navigate(`${FRONT_URL}/login`);
    await waitFor(`!!document.querySelector('#email')`, 'login form', 20000);
    await waitFor(
        `document.documentElement.getAttribute('data-theme') === 'light'`,
        'light theme',
        5000,
    );
    await shot('login_light_desktop', {
        theme: 'light',
        width: 900,
        height: 700,
        state: 'logged out',
    });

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
        await evaluate(`(() => {
            const items = [...document.querySelectorAll('[role="menuitem"]')];
            const item = items.find((el) => el.textContent.includes('Desktop')) ?? items[0];
            if (!item) throw new Error('device menu item not found');
            item.click();
            return true;
        })()`);
    }
    await waitFor(
        `location.pathname === '/alarms' && !!document.querySelector('[id^="alarmCardContainer"]')`,
        'alarm list',
        20000,
    );
    await waitForAlarms('light');
    await shot('alarms_light_desktop', {
        theme: 'light',
        width: 900,
        height: 700,
        state: 'logged in, Desktop current device',
    });

    // Settings (light desktop).
    await evaluate(`document.querySelector('#NavBar button').click()`);
    await waitForDialog('Settings');
    await shot('settings_light_desktop', {
        theme: 'light',
        width: 900,
        height: 760,
        state: 'Settings modal open',
    });

    // Alarm colors (light desktop), opened from Settings.
    await clickText('[role="dialog"] button', 'Set Alarm Colors');
    await waitForDialog('Set Alarm Colors');
    await shot('alarm_colors_light_desktop', {
        theme: 'light',
        width: 900,
        height: 760,
        state: 'Alarm colors modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    // Alarm editor (light desktop).
    await evaluate(`document.querySelector('[aria-label="Add alarm"]').click()`);
    await waitFor(`!!document.querySelector('#add_alarm_modal')`, 'add alarm dialog');
    await shot('alarm_editor_light_desktop', {
        theme: 'light',
        width: 900,
        height: 760,
        state: 'Add alarm modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    // About (light desktop), opened from the user menu.
    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialog('User Actions');
    await clickText('[role="dialog"] button', 'About Untamo');
    await waitForDialog('About Untamo');
    await shot('about_light_desktop', {
        theme: 'light',
        width: 900,
        height: 700,
        state: 'About modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    // Authenticated mobile pages (dark).
    await setViewport(390, 844);
    await reloadWithTheme('dark');
    await waitFor(`location.pathname === '/alarms'`, 'alarms route after dark reload', 15000);
    await waitForAlarms('dark');
    await shot('alarms_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'logged in, Desktop current device',
    });

    await evaluate(`document.querySelector('#NavBar button').click()`);
    await waitForDialog('Settings');
    await shot('settings_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Settings modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    await clickText('#NavBar a', 'Devices');
    await waitForDialog('Device Options');
    await shot('device_options_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Device Options modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialog('User Actions');
    await clickText('[role="dialog"] button', 'Edit Profile');
    await waitFor(`!!document.querySelector('#edit_profile_modal')`, 'edit profile modal');
    await shot('profile_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Edit profile modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    // Authenticated mobile pages (light).
    await setViewport(390, 844);
    await reloadWithTheme('light');
    await waitFor(`location.pathname === '/alarms'`, 'alarms route after light reload', 15000);
    await waitForAlarms('light');

    await evaluate(`document.querySelector('#NavBar button.avatar').click()`);
    await waitForDialog('User Actions');
    await shot('user_menu_light_mobile', {
        theme: 'light',
        width: 390,
        height: 844,
        state: 'User Actions modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    await clickText('#NavBar a', 'Devices');
    await waitForDialog('Device Options');
    await evaluate(`document.querySelector('#add-device-button').click()`);
    await waitForDialog('Insert Device Name');
    await shot('add_device_light_mobile', {
        theme: 'light',
        width: 390,
        height: 844,
        state: 'Add device modal open',
    });
    await pressEscape();
    await waitForNoDialog();

    // Register page (dark mobile, logged out). Clear any stored session before
    // the SPA boots so it does not redirect away from /register.
    await setViewport(390, 844);
    await setColorScheme('dark');
    const clearSessionId = await addInitScript(
        `try { localStorage.clear(); localStorage.setItem('ui-theme', 'dark'); } catch {}`,
    );
    await navigate(`${FRONT_URL}/register`);
    await removeInitScript(clearSessionId);
    await waitFor(
        `location.pathname === '/register' && document.body.innerText.includes('First name (Optional)')`,
        'register page',
        15000,
    );
    await waitFor(
        `document.documentElement.getAttribute('data-theme') === 'dark'`,
        'register dark theme',
        5000,
    );
    await shot('register_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Register page, logged out',
    });

    if (exceptions.length > 0) {
        throw new Error(`uncaught page exceptions: ${exceptions.join('; ')}`);
    }

    fs.writeFileSync(
        path.join(OUT_DIR, 'manifest.json'),
        JSON.stringify(
            {
                reference: 'web/ (Leptos 0.8 CSR, served by backend)',
                frontendUrl: FRONT_URL,
                serverUrl: SERVER_URL,
                capturedAt: new Date().toISOString(),
                seed: {
                    user: EMAIL,
                    devices: ['Desktop', 'Phone'],
                    currentDevice: 'Desktop',
                    alarms: [
                        {
                            label: 'Morning alarm',
                            occurrence: 'once',
                            time: '07:30',
                            date: '2099-01-01',
                            devices: ['Desktop'],
                        },
                        {
                            label: 'Evening alarm',
                            occurrence: 'once',
                            time: '19:10',
                            date: '2099-01-02',
                            devices: ['Desktop'],
                        },
                    ],
                },
                notes: [
                    'Animations and transitions are disabled via injected CSS for deterministic captures.',
                    'Captured from the Leptos web build served by backend (no Vite or Node frontend build dependency).',
                    'Legacy TypeScript baseline PNGs and manifest remain in the parent directory for migration comparison.',
                    'Goldens for native egui states live in native-gui/tests/snapshots/.',
                    'Pixel-perfect comparison is not automated because the web UI uses HTML/CSS/Tailwind and egui paints widgets itself; compare layout/copy/spacing manually.',
                ],
                screenshots: captured,
            },
            null,
            2,
        ),
    );
    console.log(`Captured ${captured.length} Leptos reference screenshots in ${OUT_DIR}`);
}

try {
    await main();
    process.exitCode = 0;
} catch (error) {
    console.error(`Reference capture failed: ${error.message}`);
    if (ws) {
        try {
            console.error('url:', await evaluate('location.href'));
            console.error('text:', await evaluate('document.body?.innerText?.slice(0, 500)'));
        } catch {}
    }
    process.exitCode = 1;
} finally {
    try {
        ws?.close();
    } catch {}
    chrome?.kill('SIGTERM');
    try {
        fs.rmSync(userDataDir, { recursive: true, force: true });
    } catch {}
}
