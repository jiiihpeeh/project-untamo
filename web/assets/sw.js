const CACHE_NAME = "untamo-shell-v1";
const RUNTIME_CACHE = "untamo-runtime-v1";
const AUTH_CACHE_KEY = "/__untamo_auth";
const UPDATE_CACHE_KEY = "/__untamo_update";

async function clearCachedAuth() {
  const cache = await caches.open(RUNTIME_CACHE);
  await Promise.all([
    cache.delete(AUTH_CACHE_KEY),
    cache.delete(UPDATE_CACHE_KEY),
  ]);
}
const APP_SHELL = [
  "/",
  "/index.html",
  "/style.css",
  "/extra.css",
  "/pkg/untamo_web.js",
  "/pkg/untamo_web_bg.wasm",
  "/fonts/Inter.woff2",
  "/favicon.svg",
  "/logo.svg",
  "/icon-128.png",
  "/icon-192.png",
  "/icon-512.png",
  "/manifest.webmanifest",
  "/assets/emoji-data.cbor",
];

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) => cache.addAll(APP_SHELL))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((key) => key !== CACHE_NAME).map((key) => caches.delete(key)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") {
    return;
  }
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) {
    return;
  }
  if (
    url.pathname.startsWith("/api/") ||
    url.pathname.startsWith("/action/") ||
    url.pathname.startsWith("/audio-resources/") ||
    url.pathname.startsWith("/v1/fcm/") ||
    url.pathname === "/ping" ||
    url.pathname === "/sw.js"
  ) {
    return;
  }

  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request)
        .then((response) => {
          const copy = response.clone();
          caches.open(CACHE_NAME).then((cache) => cache.put("/index.html", copy));
          return response;
        })
        .catch(() => caches.match("/index.html").then((cached) => cached || caches.match("/")))
    );
    return;
  }

  event.respondWith(
    fetch(request)
      .then((response) => {
        if (response.ok) {
          const copy = response.clone();
          caches.open(CACHE_NAME).then((cache) => cache.put(request, copy));
        }
        return response;
      })
      .catch(() => caches.match(request))
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((clients) => {
      for (const client of clients) {
        if ("focus" in client) {
          return client.focus();
        }
      }
      return self.clients.openWindow("/");
    })
  );
});

self.addEventListener("message", (event) => {
  const message = event.data;
  if (!message || typeof message !== "object") {
    return;
  }
  if (message.type === "untamo-auth") {
    const auth = {
      address: typeof message.address === "string" ? message.address.replace(/\/+$/, "") : "",
      token: typeof message.token === "string" ? message.token : "",
    };
    event.waitUntil(
      caches.open(RUNTIME_CACHE).then((cache) =>
        cache.put(
          AUTH_CACHE_KEY,
          new Response(JSON.stringify(auth), {
            headers: { "Content-Type": "application/json" },
          })
        )
      )
    );
  } else if (message.type === "untamo-signout") {
    event.waitUntil(clearCachedAuth());
  }
});

self.addEventListener("push", (event) => {
  event.waitUntil(
    (async () => {
      const authCache = await caches.open(RUNTIME_CACHE);
      const authResponse = await authCache.match(AUTH_CACHE_KEY);
      if (!authResponse) {
        return;
      }
      const auth = await authResponse.json();
      if (!auth || !auth.address || !auth.token) {
        return;
      }
      const response = await fetch(auth.address + "/api/update", {
        headers: {
          token: auth.token,
          Accept: "application/json",
        },
      });
      if (response.status === 401) {
        await clearCachedAuth();
        return;
      }
      if (!response.ok) {
        return;
      }
      const update = await response.json();
      await authCache.put(
        UPDATE_CACHE_KEY,
        new Response(JSON.stringify({ fetchedAt: Date.now(), token: auth.token, update }), {
          headers: { "Content-Type": "application/json" },
        })
      );
      const clients = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      for (const client of clients) {
        client.postMessage({ type: "untamo-push-sync" });
      }
      if (clients.length === 0) {
        await self.registration.showNotification("Untamo", {
          body: "Alarms updated from another device",
          tag: "untamo-sync",
          icon: "/icon-192.png",
          silent: true,
        });
      }
    })()
  );
});
