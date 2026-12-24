// Shows notifications, a page for when Nanocrew can't be reached, and takes what a phone shares.
//
// It caches nothing, not even the app's own files, so it can't show anyone something old or something
// of whoever used this browser before. Keep it that way: browsers cache the built files by themselves.
//
// A browser looks for a newer copy of this file on every visit, and that takes over at once. So if this
// one ever breaks something, the way out is a release where it only says:
//
//     self.addEventListener('install', () => self.skipWaiting());
//     self.addEventListener('activate', (event) => event.waitUntil(self.registration.unregister()));

/** Files, which a browser downloads by itself, and pages for people without an account. */
const NOT_OURS = /^\/p\/|\/(uploads|files|screenshots|pictures|export|download)(\/|$)/;

/** What was shared a moment ago, until the page that asks where it goes takes it. Never saved. */
let shared;

/** How long it waits for that, so it isn't there for whoever comes next. */
const SHARED_FOR = 2 * 60_000;

/** What a proxy says when Nanocrew isn't there, such as while it restarts. */
const NOT_THERE = [502, 503, 504];

self.addEventListener('install', () => self.skipWaiting());

self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (event) => {
    const { request } = event;
    const { pathname } = new URL(request.url);

    if (request.mode !== 'navigate') {
        return;
    }

    if (request.method === 'POST' && pathname === '/share') {
        event.respondWith(takeIn(request));
    } else if (request.method === 'GET' && !NOT_OURS.test(pathname)) {
        event.respondWith(load(request));
    }
});

self.addEventListener('message', (event) => {
    if (event.data === 'take-shared') {
        const isFresh = shared && Date.now() - shared.at < SHARED_FOR;

        event.ports[0].postMessage(isFresh ? shared.content : undefined);
        shared = undefined;
    } else if (event.data === 'forget-shared') {
        shared = undefined;
    }
});

self.addEventListener('push', (event) => {
    event.waitUntil(show(event.data));
});

self.addEventListener('notificationclick', (event) => {
    event.notification.close();
    event.waitUntil(open(address(event.notification.data)));
});

async function load(request) {
    const answer = await fetch(request).catch(() => undefined);

    // Nanocrew's own answers say that they depend on who asks for them, also when it's an error...
    return !answer || (NOT_THERE.includes(answer.status) && !/x-inertia/i.test(answer.headers.get('vary')))
        ? unreachable()
        : answer;
}

/** Keep what was shared out of the server until someone has chosen a chat and pressed Send. */
async function takeIn(request) {
    const form = await request.formData();
    const words = ['title', 'text', 'url'].map((name) => String(form.get(name) ?? '').trim());

    const content = {
        // Most apps put the address in the text too...
        text: words
            .filter(
                (part, at) =>
                    part &&
                    !words.some((other, i) => i !== at && other.includes(part) && (other !== part || i < at)),
            )
            .join('\n'),
        files: form.getAll('files').filter((file) => file instanceof File && file.size > 0),
    };

    // An app that's open takes it right there. Loading another page would drop the files picked in it...
    for (const page of await ownPages()) {
        if ((await ask(page, { share: content })) === 'taken') {
            return new Response(null, { status: 204 });
        }
    }

    shared = { content, at: Date.now() };

    return Response.redirect('/share', 303);
}

/** The server doesn't send one about a chat that's in front of someone. */
async function show(data) {
    const { title, body, tag, url } = data.json();

    await self.registration.showNotification(title, {
        body,
        tag,
        renotify: true,
        icon: '/icons/192.png',
        badge: '/icons/badge.png',
        data: url,
    });
}

async function ownPages() {
    const pages = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });

    return pages.filter((page) => !new URL(page.url).pathname.startsWith('/p/'));
}

/** Show a page, in the window that already has it or else in one where nothing gets lost. */
async function open(url) {
    const pages = await Promise.all(
        (await ownPages()).map(async (page) => ({ page, ...(await ask(page, 'where')) })),
    );
    const best =
        pages.find(({ href }) => href === url) ?? pages.find(({ isFree }) => isFree) ?? pages[0];

    if (best) {
        await best.page.focus().catch(() => undefined);

        // If it can't go there now, it says so and leaves that to them...
        if (await ask(best.page, { open: url })) {
            return;
        }
    }

    await self.clients.openWindow(url);
}

/** Ask a page, because only it knows where it is by now and what's in it. `lib/worker.ts` answers. */
function ask(page, question) {
    return new Promise((resolve) => {
        const { port1, port2 } = new MessageChannel();
        const answer = (given) => {
            port1.close();
            resolve(given);
        };

        port1.onmessage = ({ data }) => answer(data);
        page.postMessage(question, [port2]);
        setTimeout(answer, 1000);
    });
}

/** Only ever a page of this app. */
function address(path) {
    const url = new URL(path, self.location.origin);

    return url.origin === self.location.origin ? url.href : self.location.origin;
}

function unreachable() {
    return new Response(PAGE, {
        status: 503,
        headers: { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' },
    });
}

/** Stands in at the address someone asked for, and loads that again once the server answers. */
const PAGE = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>Can’t reach Nanocrew</title>
<style>
:root { color-scheme: light; --back: #fefcfb; --text: #1e1915; --soft: #635a54; --line: #cbc3bd; }
[data-theme=dark] { color-scheme: dark; --back: #13100e; --text: #f0ebe7; --soft: #b0a7a0; --line: #514842; }
body { display: grid; place-content: center; justify-items: center; gap: 1rem; min-height: 100dvh; margin: 0; padding: 1.5rem; box-sizing: border-box; background: var(--back); color: var(--text); font: 0.875rem/1.5 ui-sans-serif, system-ui, sans-serif; text-align: center; }
svg { width: 3rem; }
h1 { margin: 0; font-size: 1.25rem; font-weight: 600; }
p { margin: 0; max-width: 22rem; color: var(--soft); }
button { min-height: 2.5rem; padding: 0 1rem; border: 1px solid var(--line); border-radius: 0.5rem; background: none; color: inherit; font: inherit; font-weight: 500; }
</style>
</head>
<body>
<svg viewBox="0 0 5 5" shape-rendering="crispEdges" aria-hidden="true"><path fill="#e0643c" d="M1 0h1v1h-1zM3 0h1v1h-1zM0 1h1v1h-1zM1 1h1v1h-1zM2 1h1v1h-1zM3 1h1v1h-1zM4 1h1v1h-1zM0 2h1v1h-1zM2 2h1v1h-1zM4 2h1v1h-1zM0 3h1v1h-1zM1 3h1v1h-1zM2 3h1v1h-1zM3 3h1v1h-1zM4 3h1v1h-1zM0 4h1v1h-1zM1 4h1v1h-1zM3 4h1v1h-1zM4 4h1v1h-1z"/></svg>
<h1>Can’t reach Nanocrew</h1>
<p role="status">You’re offline, or the server isn’t answering. This page opens by itself as soon as it does. Text you typed in a chat is kept.</p>
<button type="button">Try again</button>
<script>
(() => {
    let theme = 'system';

    try {
        theme = localStorage.getItem('theme') ?? theme;
    } catch {}

    const system = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    document.documentElement.dataset.theme = theme === 'system' ? system : theme;

    const look = async () => {
        const answer = await fetch('/up', { cache: 'no-store' }).catch(() => undefined);

        if (answer?.ok) {
            location.reload();
        }
    };

    document.querySelector('button').addEventListener('click', () => location.reload());
    addEventListener('online', look);
    document.addEventListener('visibilitychange', look);
    setInterval(() => document.hidden || look(), 5000);
})();
</script>
</body>
</html>`;
