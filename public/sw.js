// Shows notifications while no page is open. It caches nothing.

self.addEventListener('push', (event) => {
    event.waitUntil(show(event.data));
});

self.addEventListener('notificationclick', (event) => {
    event.notification.close();
    event.waitUntil(open(address(event.notification.data)));
});

async function show(data) {
    const { title, body, tag, url } = data.json();
    const pages = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });

    // It's in front of them already...
    if (pages.some((page) => page.focused && page.url.split(/[?#]/)[0] === address(url))) {
        return;
    }

    await self.registration.showNotification(title, {
        body,
        tag,
        renotify: true,
        icon: '/icons/192.png',
        badge: '/icons/badge.png',
        data: url,
    });
}

async function open(url) {
    const pages = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
    const page = pages.find((page) => page.url === url) ?? pages[0];

    if (!page) {
        await self.clients.openWindow(url);

        return;
    }

    await page.focus();

    if (page.url !== url) {
        // A page this worker doesn't control can't be sent anywhere...
        await page.navigate(url).catch(() => self.clients.openWindow(url));
    }
}

/** Only ever a page of this app. */
function address(path) {
    const url = new URL(path, self.location.origin);

    return url.origin === self.location.origin ? url.href : self.location.origin;
}
