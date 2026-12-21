// Captures reference screenshots of the TypeScript/Preact frontend for visual
// comparison with the egui golden snapshots.
//
// Prerequisites:
//   - backend test server on UNTAMO_REF_SERVER (default http://127.0.0.1:3002)
//     seeded with demo@example.com / Correct-Horse-Battery-Staple-77!,
//     devices Desktop + Phone, and two Once alarms:
//       Morning alarm 07:30 on 2099-01-01 (Desktop)
//       Evening alarm 19:10 on 2099-01-02 (Desktop)
//   - frontend Vite dev server on UNTAMO_REF_FRONT (default http://127.0.0.1:5191)
//   - `old_experiments/front/node_modules` installed (puppeteer)
//
// Run from the repository root:
//   node egui/tests/reference/capture.mjs

import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import path from 'node:path';

const require = createRequire(new URL('../../../old_experiments/front/package.json', import.meta.url));
const puppeteer = require('puppeteer');

const OUT_DIR = path.dirname(fileURLToPath(import.meta.url));
const FRONT_URL = process.env.UNTAMO_REF_FRONT ?? 'http://127.0.0.1:5191';
const SERVER_URL = process.env.UNTAMO_REF_SERVER ?? 'http://127.0.0.1:3002';
const EMAIL = process.env.UNTAMO_REF_EMAIL ?? 'demo@example.com';
const PASSWORD = process.env.UNTAMO_REF_PASSWORD ?? 'Correct-Horse-Battery-Staple-77!';

const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const browser = await puppeteer.launch({
    headless: true,
    args: ['--no-sandbox', '--disable-setuid-sandbox'],
});

const captured = [];

async function openPage({ width, height, theme, store }) {
    const page = await browser.newPage();
    await page.setViewport({ width, height, deviceScaleFactor: 1 });
    await page.emulateMediaFeatures([
        { name: 'prefers-color-scheme', value: theme === 'dark' ? 'dark' : 'light' },
    ]);
    await page.evaluateOnNewDocument(
        ({ server, theme, store }) => {
            localStorage.setItem('ui-theme', theme);
            if (store) {
                localStorage.setItem('store', store);
            } else {
                const ws = server.replace(/^http/, 'ws');
                localStorage.setItem(
                    'store',
                    JSON.stringify({
                        state: {
                            address: server,
                            wsAddress: ws,
                            wsAction: `${ws}/action`,
                            wsRegister: `${ws}/register-check`,
                        },
                        version: 0,
                    }),
                );
            }
            document.addEventListener('DOMContentLoaded', () => {
                const style = document.createElement('style');
                style.textContent =
                    '*, *::before, *::after { animation: none !important; transition: none !important; caret-color: transparent !important; }';
                document.head.appendChild(style);
            });
        },
        { server: SERVER_URL, theme, store: store ?? null },
    );
    return page;
}

async function shot(page, name, { theme, width, height, state }) {
    await page.setViewport({ width, height, deviceScaleFactor: 1 });
    await delay(450);
    const file = path.join(OUT_DIR, `${name}.png`);
    await page.screenshot({ path: file });
    captured.push({ name, file: `${name}.png`, width, height, theme, state });
}

async function waitForAlarms(page) {
    await page.waitForFunction(
        () => document.querySelector('[id^="alarmCardContainer"]'),
        { timeout: 15000 },
    );
    await page.waitForFunction(
        () => document.querySelectorAll('.toast .alert').length === 0,
        { timeout: 9000 },
    );
    await delay(300);
}

async function openModal(page, action) {
    await page.evaluate((action) => {
        window.__store.getState()[action](true);
    }, action);
    await delay(350);
}

try {
    // Login page (light desktop) and login flow to obtain an authenticated store.
    const loginPage = await openPage({ width: 900, height: 700, theme: 'light' });
    await loginPage.goto(FRONT_URL, { waitUntil: 'domcontentloaded', timeout: 20000 });
    await loginPage.waitForSelector('#email', { timeout: 15000 });
    await shot(loginPage, 'login_light_desktop', {
        theme: 'light',
        width: 900,
        height: 700,
        state: 'logged out',
    });
    await loginPage.type('#email', EMAIL);
    await loginPage.type('#password', PASSWORD);
    await loginPage.click('#submit');
    await loginPage.waitForFunction(
        () => window.__store?.getState()?.sessionValid === 'valid',
        { timeout: 15000 },
    );
    await loginPage.waitForFunction(
        () => (window.__store?.getState()?.devices?.length ?? 0) > 0,
        { timeout: 15000 },
    );
    await loginPage.evaluate(() => {
        const state = window.__store.getState();
        if (!state.currentDevice && state.devices.length > 0) {
            state.setCurrentDevice(state.devices[0].id);
        }
    });
    await loginPage.waitForFunction(() => location.pathname === '/alarms', { timeout: 15000 });
    await waitForAlarms(loginPage);
    const storeJson = await loginPage.evaluate(() => localStorage.getItem('store'));
    await shot(loginPage, 'alarms_light_desktop', {
        theme: 'light',
        width: 900,
        height: 700,
        state: 'logged in, Desktop current device',
    });

    // Settings (light desktop).
    await openModal(loginPage, 'setShowSettings');
    await shot(loginPage, 'settings_light_desktop', {
        theme: 'light',
        width: 900,
        height: 760,
        state: 'Settings modal open',
    });
    await loginPage.evaluate(() => window.__store.getState().setShowSettings(false));

    // Alarm editor (light desktop).
    await openModal(loginPage, 'setShowAddAlarm');
    await shot(loginPage, 'alarm_editor_light_desktop', {
        theme: 'light',
        width: 900,
        height: 760,
        state: 'Add alarm modal open',
    });
    await loginPage.evaluate(() => window.__store.getState().setShowAddAlarm(false));

    // Alarm colors (light desktop).
    await openModal(loginPage, 'setShowColor');
    await shot(loginPage, 'alarm_colors_light_desktop', {
        theme: 'light',
        width: 900,
        height: 760,
        state: 'Alarm colors modal open',
    });
    await loginPage.evaluate(() => window.__store.getState().setShowColor(false));

    // About (light desktop).
    await openModal(loginPage, 'setShowAbout');
    await shot(loginPage, 'about_light_desktop', {
        theme: 'light',
        width: 900,
        height: 700,
        state: 'About modal open',
    });
    await loginPage.close();

    // Authenticated mobile pages.
    const darkMobile = await openPage({
        width: 390,
        height: 844,
        theme: 'dark',
        store: storeJson,
    });
    await darkMobile.goto(FRONT_URL, { waitUntil: 'domcontentloaded', timeout: 20000 });
    await waitForAlarms(darkMobile);
    await darkMobile.waitForFunction(() => document.documentElement.classList.contains('dark'));
    await darkMobile.waitForFunction(
        () => document.querySelectorAll('.toast .alert').length === 0,
        { timeout: 9000 },
    );
    await shot(darkMobile, 'alarms_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'logged in, Desktop current device',
    });
    await openModal(darkMobile, 'setShowSettings');
    await shot(darkMobile, 'settings_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Settings modal open',
    });
    await darkMobile.evaluate(() => window.__store.getState().setShowSettings(false));
    await openModal(darkMobile, 'setShowDeviceMenu');
    await shot(darkMobile, 'device_options_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Device Options modal open',
    });
    await darkMobile.evaluate(() => window.__store.getState().setShowDeviceMenu(false));
    await openModal(darkMobile, 'setShowEditProfile');
    await shot(darkMobile, 'profile_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Edit profile modal open',
    });
    await darkMobile.close();

    const lightMobile = await openPage({
        width: 390,
        height: 844,
        theme: 'light',
        store: storeJson,
    });
    await lightMobile.goto(FRONT_URL, { waitUntil: 'domcontentloaded', timeout: 20000 });
    await waitForAlarms(lightMobile);
    await openModal(lightMobile, 'setShowUserMenu');
    await shot(lightMobile, 'user_menu_light_mobile', {
        theme: 'light',
        width: 390,
        height: 844,
        state: 'User Actions modal open',
    });
    await lightMobile.evaluate(() => window.__store.getState().setShowUserMenu(false));
    await openModal(lightMobile, 'setShowAddDevice');
    await shot(lightMobile, 'add_device_light_mobile', {
        theme: 'light',
        width: 390,
        height: 844,
        state: 'Add device modal open',
    });
    await lightMobile.close();

    // Register page (dark mobile, logged out). Navigator redirects direct
    // loads to /login, so reach it through the navbar Register link.
    const registerPage = await openPage({ width: 390, height: 844, theme: 'dark' });
    await registerPage.goto(FRONT_URL, { waitUntil: 'domcontentloaded', timeout: 20000 });
    await registerPage.waitForFunction(() => location.pathname === '/login', { timeout: 15000 });
    // Wait for the initial 600ms session validation cycle to settle so the
    // Navigator does not redirect away from /register while capturing.
    await delay(1300);
    await registerPage.evaluate(() => {
        window.history.pushState(null, '', '/register');
        window.dispatchEvent(new PopStateEvent('popstate'));
    });
    await registerPage.waitForFunction(
        () =>
            location.pathname === '/register' &&
            document.body.innerText.includes('First name (Optional)'),
        { timeout: 15000 },
    );
    await delay(400);
    await shot(registerPage, 'register_dark_mobile', {
        theme: 'dark',
        width: 390,
        height: 844,
        state: 'Register page, logged out',
    });
    await registerPage.close();

    fs.writeFileSync(
        path.join(OUT_DIR, 'manifest.json'),
        JSON.stringify(
            {
                reference: 'old_experiments/front/ (TypeScript + Preact + DaisyUI)',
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
                    'Goldens for the same states live in egui/crates/untamo-egui/tests/snapshots/.',
                    'Pixel-perfect comparison is not automated because the reference uses HTML/CSS/Tailwind and egui paints widgets itself; compare layout/copy/spacing manually.',
                ],
                screenshots: captured,
            },
            null,
            2,
        ),
    );
    console.log(`Captured ${captured.length} reference screenshots in ${OUT_DIR}`);
} finally {
    await browser.close();
}
