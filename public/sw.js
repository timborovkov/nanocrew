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
const NOT_OURS = /^\/(p|guest)\/|\/(uploads|files|screenshots|pictures|export|download)(\/|$)/;

/**
 * What was shared, in order, until a page says that it's in a chat or not wanted. The pages show it, but
 * they may be loaded again at any moment. Never saved.
 */
let waiting = [];

/** Whoever the pages last said is signed in. Empty for nobody, and missing while they haven't said. */
let person;

/** How long it waits once a page has it, so it isn't there for whoever comes next. */
const SHARED_FOR = 2 * 60_000;

/**
 * How long it waits at most for the first page, such as without a connection. A browser stops this file
 * within a minute when nothing asks for it, so that only lasts while our page for that is in sight.
 */
const UNSEEN_FOR = 60 * 60_000;

/** How much waits at most, because any site can send something here. What came first stays. */
const MOST = 10;
const ROOM = 100 * 1024 * 1024;

/** How long a page may take to say something, and one that's in front of someone and busy. */
const PATIENCE = 1000;
const BUSY = 10_000;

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

self.addEventListener('message', ({ data, ports }) => {
    if (data.person !== undefined) {
        nowHere(data.person);
    }

    const done = new Set(data.done);

    keep(data.keep ?? []);
    waiting = waiting.filter(({ id }) => !done.has(id));
    ports[0]?.postMessage(waiting);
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
    // Something that isn't a form at all has nothing to keep...
    const form = isFromElsewhere(request) ? undefined : await request.formData().catch(() => undefined);

    if (!form) {
        return Response.redirect('/share', 303);
    }

    const words = ['title', 'text', 'url'].map((name) => String(form.get(name) ?? '').trim());

    const share = {
        id: crypto.randomUUID(),
        person,
        until: Date.now() + UNSEEN_FOR,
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

    keep([]);
    waiting.push(share);

    // An app that's open takes it right there. Loading another page would drop the files picked in it...
    const taker = await findTaker();

    // Whoever shared it may be gone by now...
    if (waiting.includes(share)) {
        const isTheirs = taker && (share.person ?? taker.person) === taker.person;

        if (isTheirs) {
            share.person = taker.person;
            keep(taker.shares);
        }

        makeRoom(share);

        if (isTheirs && (await ask(taker.page, { share }, BUSY)) === 'taken') {
            startClock(share);

            return new Response(null, { status: 204 });
        }
    }

    return Response.redirect('/share', 303);
}

/**
 * Whether another site sent it. A phone's share menu says nothing about where it comes from, and a site
 * can keep quiet too. So this only stops the simplest ones: people see each share before it goes anywhere.
 */
function isFromElsewhere({ referrer, headers }) {
    return (
        headers.get('sec-fetch-site') === 'cross-site' ||
        (/^https?:/.test(referrer) && new URL(referrer).origin !== self.location.origin)
    );
}

function startClock(share) {
    share.until = Math.min(share.until, Date.now() + SHARED_FOR);
}

/** What someone shared is only for them. Nobody can sign in without a page that said who was here. */
function nowHere(next) {
    person = next;
    waiting = waiting.filter((share) => {
        share.person ??= person;
        startClock(share);

        return person !== '' && share.person === person;
    });
}

/** Hold on to what a page has, before what came since, and let go of what's too old. */
function keep(shares) {
    const until = Date.now() + SHARED_FOR;
    const isNew = (old) => Date.now() < old.until && !shares.some(({ id }) => id === old.id);

    waiting = [...shares.map((share) => ({ ...share, until })), ...waiting.filter(isNew)];
}

/** Leave the last one out if it's too much, and only say that there was something. */
function makeRoom(share) {
    const size = waiting
        .flatMap(({ text, files }) => [text.length, ...files.map((file) => file.size)])
        .reduce((sum, bytes) => sum + bytes, 0);

    if (waiting.length > MOST || size > ROOM) {
        Object.assign(share, { text: '', files: [], isLeftOut: true });
        waiting = waiting.filter((other) => other === share || !other.isLeftOut);
    }
}

/** The window that takes what's shared, and what it has already. */
async function findTaker() {
    const silent = new Set();
    const answers = (await ownPages()).map(async (page) => {
        silent.add(page.id);
        const answer = await ask(page, 'takes', BUSY);
        silent.delete(page.id);

        return answer ? { page, ...answer } : Promise.reject(new Error('It doesn’t.'));
    });

    // A window in the background may be asleep, but one that's in front only needs a moment...
    const nobody = new Promise((resolve) => {
        setTimeout(async () => {
            const isBusy = (await ownPages()).some(
                ({ id, visibilityState }) => silent.has(id) && visibilityState === 'visible',
            );

            if (!isBusy) {
                resolve();
            }
        }, PATIENCE);
    });

    return Promise.race([Promise.any(answers).catch(() => undefined), nobody]);
}

/** The server doesn't send one about a chat that's in front of someone. */
async function show(data) {
    const { title, body, tag, url, waiting: count } = data.json();

    await Promise.all([
        self.registration.showNotification(title, {
            body,
            tag,
            renotify: true,
            icon: '/icons/192.png',
            badge: '/icons/badge.png',
            data: url,
        }),
        badge(count).catch(() => undefined),
    ]);
}

/** How many approvals wait, on the app's icon. An older server doesn't say. */
async function badge(count) {
    const { navigator } = self;

    if (count > 0) {
        await navigator?.setAppBadge?.(count);
    } else if (count === 0) {
        await navigator?.clearAppBadge?.();
    }
}

/** The windows of people with an account. One may be an artifact's own, and says so when it's asked. */
async function ownPages() {
    const pages = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });

    return pages.filter((page) => !/^\/(p|guest)\//.test(new URL(page.url).pathname));
}

/** Show a page, in the window that already has it or else in one where nothing gets lost. */
async function open(url) {
    const answers = await Promise.all(
        (await ownPages()).map(async (page) => ({ page, ...(await ask(page, 'where')) })),
    );
    // An artifact in a window of its own is another app, so nothing of ours goes there...
    const pages = answers.filter(({ isArtifact }) => !isArtifact);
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
function ask(page, question, patience = PATIENCE) {
    return new Promise((resolve) => {
        const { port1, port2 } = new MessageChannel();
        const answer = (given) => {
            port1.close();
            resolve(given);
        };

        port1.onmessage = ({ data }) => answer(data);
        page.postMessage(question, [port2]);
        setTimeout(answer, patience);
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
:root { color-scheme: light; --background: #ffffff; --foreground: #15171a; --muted-foreground: #565c65; }
[data-theme=dark] { color-scheme: dark; --background: #0f1012; --foreground: #f1f2f4; --muted-foreground: #a7adb6; }
body { display: grid; place-content: center; justify-items: center; gap: 1rem; min-height: 100dvh; margin: 0; padding: 1.5rem; box-sizing: border-box; background: var(--background); color: var(--foreground); font: 0.875rem/1.5 ui-sans-serif, system-ui, sans-serif; text-align: center; }
svg { width: 3rem; fill: currentColor; }
h1 { margin: 0; font-size: 1.25rem; font-weight: 600; }
p { margin: 0; max-width: 22rem; color: var(--muted-foreground); }
button { min-height: 2.5rem; padding: 0 1rem; border: 0; border-radius: 0.625rem; background: var(--foreground); color: var(--background); font: inherit; font-weight: 500; }
</style>
</head>
<body>
<svg viewBox="0 0 160 160" aria-hidden="true"><path d="M0 160V0h80a80 80 0 0 1 80 80v80h-40V80a40 40 0 0 0-40-40H40v120zM60 160V90h20a20 20 0 0 1 20 20v50z"/></svg>
<h1>Can’t reach Nanocrew</h1>
<p role="status">You’re offline, or the server isn’t answering. This page opens by itself as soon as it does. Text you typed in a chat is kept.</p>
<p id="shared" hidden>What you shared waits only while this page is open.</p>
<button type="button">Try again</button>
<script>
(() => {
    let theme = 'system';

    try {
        theme = localStorage.getItem('theme') ?? theme;
    } catch {}

    const system = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    document.documentElement.dataset.theme = theme === 'system' ? system : theme;

    document.querySelector('#shared').hidden = location.pathname !== '/share';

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
