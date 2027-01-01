use laravel::prelude::*;

use crate::actions::libraries;
use crate::actions::sources::{FONTS, SCRIPTS, STYLES};

/// Hands itself over to the HTML it gets from the page around it. There's nothing of any artifact in here,
/// so its address tells nobody anything.
const FRAME: &str = r#"<!doctype html>
<html lang="en">
    <head>
        <meta charset="utf-8" />
        <title>Artifact</title>
        <script>
            (() => {
                const app = window.parent;
                const isFromApp = (event) => app !== window && event.source === app;

                // Following a link in here is blocked, so the page around this one offers to open it...
                const follow = (event) => {
                    const link = event
                        .composedPath()
                        .find((part) => part.localName === 'a' && part.href);

                    if (!link || event.defaultPrevented) {
                        return;
                    }

                    // One that can't be read stays as it is, and the app ignores it...
                    const address = link.href.baseVal ?? link.href;
                    const href = URL.canParse(address, document.baseURI)
                        ? new URL(address, document.baseURI).href
                        : address;

                    // Browsers don't run these in a sandbox, though any other script in here may do the same...
                    if (href.startsWith('javascript:')) {
                        event.preventDefault();
                        (0, eval)(decodeURIComponent(href.slice('javascript:'.length)));
                    } else if (href.split('#')[0] !== location.href.split('#')[0]) {
                        event.preventDefault();
                        app.postMessage({ link: href }, '*');
                    }
                };

                // Only scripts handle a form. Sending it is blocked too, and would leave an empty page...
                const stay = (event) => {
                    const method =
                        event.submitter?.getAttribute('formmethod') ?? event.target.getAttribute('method');

                    // This kind only closes a dialog...
                    if (method?.toLowerCase() !== 'dialog') {
                        event.preventDefault();
                    }
                };

                const print = (event) => {
                    if (isFromApp(event) && event.data?.print) {
                        window.print();
                    }
                };

                // No policy covers a call to another browser, which can reach any server...
                delete window.RTCPeerConnection;
                delete window.webkitRTCPeerConnection;

                // What moves in here can take all the time there is to draw what someone types beside it. So
                // an animation that takes long leaves as much again free, unless they're busy in here, and
                // holds still while they type. Without that break, some browsers never get to telling it
                // that they do. It asks for its next frame as always, and only gets it later...
                const LONG = 25;
                const LONGEST_REST = 2000;
                const PAUSE = 400;
                const nextFrame = requestAnimationFrame.bind(window);
                const asked = new Map();
                let lastId = 0;
                let isComing = false;
                let isLong = false;
                let before = 0;
                let quietUntil = 0;

                const draw = (time) => {
                    let wait = 0;

                    if (before) {
                        const took = time - before;
                        isLong = took > LONG;
                        wait = isLong && !document.hasFocus() ? Math.min(took, LONGEST_REST) : 0;
                        before = 0;
                    }

                    if (isLong) {
                        wait = Math.max(wait, quietUntil - performance.now());
                    }

                    if (wait > 0) {
                        setTimeout(() => nextFrame(draw), wait);

                        return;
                    }

                    const callbacks = [...asked];
                    isComing = false;
                    callbacks.forEach(([id, callback]) => {
                        // One of them may have called off another...
                        if (asked.delete(id)) {
                            try {
                                callback(time);
                            } catch (error) {
                                reportError(error);
                            }
                        }
                    });
                    before = isComing ? time : 0;
                };

                // What CSS moves asks for no frames, so two of them tell whether drawing it takes long...
                let isHolding = false;
                const goOn = (held) => {
                    const wait = quietUntil - performance.now();

                    if (wait > 0) {
                        setTimeout(() => goOn(held), wait);

                        return;
                    }

                    isHolding = false;
                    held.filter(({ playState }) => playState === 'paused').forEach((one) => one.play());
                };
                const hold = (event) => {
                    if (!isFromApp(event) || !event.data?.typing) {
                        return;
                    }

                    quietUntil = performance.now() + PAUSE;

                    if (!isHolding) {
                        isHolding = true;
                        nextFrame((first) =>
                            nextFrame((second) => {
                                const held =
                                    second - first > LONG
                                        ? document
                                              .getAnimations()
                                              .filter(({ playState }) => playState === 'running')
                                        : [];

                                held.forEach((one) => one.pause());
                                goOn(held);
                            }),
                        );
                    }
                };

                window.requestAnimationFrame = (callback) => {
                    asked.set(++lastId, callback);

                    if (!isComing) {
                        isComing = true;
                        nextFrame(draw);
                    }

                    return lastId;
                };
                window.cancelAnimationFrame = (id) => void asked.delete(id);

                // What it remembers. The app has that and asks the server to save it, because nothing in here
                // may. These limits are the server's too, in actions::artifact_data...
                const MOST = { key: 200, value: 64 * 1024, entries: 1000, bytes: 512 * 1024 };
                const REASONS = {
                    Conflict: 'Someone else changed this first. Read it again, then change it.',
                    Full: 'There is no room for that.',
                    Invalid: 'A key has 1 to 200 characters, and a value is JSON of up to 64 KB.',
                    NotSaved: 'That did not save.',
                    ReadOnly: 'Nothing can be saved here.',
                    TooOften: 'That is too much at once. Try again in a minute.',
                };
                // Half an emoji can't be sent...
                const isKey = (key) => key && key.length <= MOST.key && key.isWellFormed();
                const failure = (name) => Object.assign(new Error(REASONS[name] ?? name), { name });
                const bytes = (text) => new TextEncoder().encode(text).length;
                const sent = new Map();
                let lastSave = 0;
                let canSave = false;
                // Who looks at it, as the page around this one knows them, or null if nobody does...
                let me = null;
                const named = (person) =>
                    person ? Object.freeze({ name: person.name, role: person.role }) : null;
                let readAt = 0;

                const remember = (scope) => {
                    let saved = new Map();
                    // What was set here and isn't saved yet, by key. One that goes is null...
                    const drafts = new Map();
                    // What still has to be done with each key, one after the other...
                    const lines = new Map();
                    const listeners = new Set();

                    const text = (key) =>
                        (drafts.has(key) ? drafts.get(key) : saved.get(key)?.value) ?? undefined;
                    const keys = () =>
                        [...new Set([...saved.keys(), ...drafts.keys()])].filter(
                            (key) => text(key) !== undefined,
                        );
                    const get = (key) => {
                        const value = text(`${key}`);

                        return value === undefined ? undefined : JSON.parse(value);
                    };

                    // Tell the artifact what looks different now, other than by its own doing...
                    const changing = (change) => {
                        const before = new Map(keys().map((key) => [key, text(key)]));
                        change();
                        const now = new Set([...before.keys(), ...keys()]);
                        const changed = [...now].filter((key) => before.get(key) !== text(key));

                        if (changed.length > 0) {
                            listeners.forEach((listener) => {
                                try {
                                    listener(changed);
                                } catch (error) {
                                    reportError(error);
                                }
                            });
                        }
                    };

                    const send = (key, value, version, isKept) =>
                        new Promise((resolve, reject) => {
                            if (!canSave) {
                                throw failure('ReadOnly');
                            }

                            // Someone wrote over what this one goes by...
                            if (scope === 'shared' && version === undefined) {
                                throw failure('Conflict');
                            }

                            sent.set(++lastSave, { resolve, reject });
                            app.postMessage(
                                { save: { id: lastSave, scope, key, value, version, isKept } },
                                '*',
                            );
                        });

                    const written = (value) => {
                        const json = JSON.stringify(value);

                        if (json === undefined) {
                            throw new TypeError('Give a value that JSON can hold. To delete one, use remove.');
                        }

                        if (bytes(json) > MOST.value) {
                            throw failure('Invalid');
                        }

                        return json;
                    };

                    // All that wait are done together. One that fails is left out, and the others go on...
                    const updated = async (key, calls) => {
                        for (let tries = 1; ; tries += 1) {
                            const entry = saved.get(key);
                            let value = entry?.value;

                            for (const call of [...calls]) {
                                try {
                                    const old = value === undefined ? undefined : JSON.parse(value);
                                    value = written(await call.change(old));
                                } catch (error) {
                                    calls.splice(calls.indexOf(call), 1);
                                    call.reject(error);
                                }
                            }

                            if (calls.length === 0) {
                                return entry?.version ?? 0;
                            }

                            drafts.set(key, value);

                            try {
                                return await send(key, value, entry?.version ?? 0);
                            } catch (error) {
                                if (error.name !== 'Conflict' || tries === 10) {
                                    throw error;
                                }
                            }
                        }
                    };

                    // People's own things only ever come from themselves, so there the last one counts...
                    const goesBy = (version) => (scope === 'shared' ? version : undefined);

                    const work = async (key, line) => {
                        let [{ version }] = line;
                        let isKept = false;

                        while (line.length > 0) {
                            const [step] = line;

                            try {
                                version = step.isUpdate
                                    ? await updated(key, step.calls)
                                    : await (step.sending ?? send(key, step.value, goesBy(version), step.isKept));
                                line.shift();
                                step.calls.forEach(({ resolve }) => resolve());
                                isKept = false;
                            } catch (error) {
                                // Nothing goes by what was there, so what came after it still counts...
                                if (scope === 'mine') {
                                    line.shift();
                                    step.calls.forEach(({ reject }) => reject(error));
                                    isKept = step.isKept;

                                    continue;
                                }

                                // What was set after it went by it...
                                isKept = line.at(-1).isKept;
                                line.splice(0).forEach(({ calls }) =>
                                    calls.forEach(({ reject }) => reject(error)),
                                );
                            }
                        }

                        lines.delete(key);

                        if (!isKept) {
                            changing(() => drafts.delete(key));
                        }
                    };

                    const add = (key, { change, ...step }) =>
                        new Promise((resolve, reject) => {
                            const call = { change, resolve, reject };
                            const line = lines.get(key);
                            const next = line?.length > 1 ? line.at(-1) : undefined;

                            if ('value' in step) {
                                drafts.set(key, step.value);

                                // All in here is gone once they close this, so the page around it gets the newest
                                // at once, and only sends the last of those that wait. An update still has to
                                // work out its own first...
                                if (scope === 'mine' && !line?.some(({ isUpdate }) => isUpdate)) {
                                    step.sending = send(key, step.value, undefined, step.isKept);
                                    step.sending.catch(() => undefined);
                                }
                            }

                            // Only the newest has to be saved, of those that didn't leave yet...
                            if (next && next.isUpdate === step.isUpdate) {
                                Object.assign(next, step).calls.push(call);
                            } else if (line) {
                                line.push({ ...step, calls: [call] });
                            } else {
                                const version = goesBy(saved.get(key)?.version ?? 0);
                                const started = [{ ...step, version, calls: [call] }];
                                lines.set(key, started);
                                void work(key, started);
                            }
                        });

                    const ask = async (key, step) => {
                        if (!canSave) {
                            throw failure('ReadOnly');
                        }

                        if (!isKey(`${key}`)) {
                            throw failure('Invalid');
                        }

                        await add(`${key}`, step());
                    };

                    return {
                        get,
                        keys,
                        size: (of) => of.reduce((sum, key) => sum + bytes(key) + bytes(text(key)), 0),
                        // Whether it's only in this tab, because it couldn't be saved...
                        isLeft: (key) => drafts.has(key) && !lines.has(key),
                        read: (entries) =>
                            changing(() => {
                                saved = new Map(Object.entries(entries));
                            }),
                        // What localStorage has stays there until the tab goes, also if it can't be saved...
                        keep: (key, value) =>
                            void add(key, {
                                value: value === null ? null : written(value),
                                isKept: true,
                            }).catch(() => undefined),
                        face: Object.freeze({
                            get,
                            all: () => Object.fromEntries(keys().map((key) => [key, get(key)])),
                            set: (key, value) => ask(key, () => ({ value: written(value) })),
                            remove: (key) => ask(key, () => ({ value: null })),
                            update: (key, change) => ask(key, () => ({ isUpdate: true, change })),
                            onChange: (listener) => {
                                listeners.add(listener);

                                return () => void listeners.delete(listener);
                            },
                        }),
                    };
                };

                // A message to its nano. The page around this one shows it, and only someone who presses Send there
                // sends it. The limit is the server's too, in http::handlers::artifact_messages...
                const MOST_TEXT = 4000;
                const UNSENT = {
                    Invalid: 'A message is text of 1 to 4,000 characters.',
                    ReadOnly: 'No message can be sent from here.',
                    Waiting: 'Another message still waits for them to send or dismiss it.',
                };
                const unsent = (name) =>
                    Object.assign(new Error(UNSENT[name] ?? name), { name });
                const offered = new Map();
                let lastOffer = 0;
                let canSend = false;
                const offer = (text) =>
                    new Promise((resolve, reject) => {
                        if (typeof text !== 'string' || /^[\s\0\u0085]*$/.test(text) || text.length > MOST_TEXT) {
                            throw unsent('Invalid');
                        }

                        if (!canSend) {
                            throw unsent('ReadOnly');
                        }

                        offered.set(++lastOffer, { resolve, reject });
                        app.postMessage({ offer: { id: lastOffer, text } }, '*');
                    });
                const answer = ({ offered: id, outcome }) => {
                    const waiting = offered.get(id);
                    offered.delete(id);

                    if (outcome === 'sent' || outcome === 'dismissed') {
                        waiting?.resolve(outcome === 'sent');
                    } else {
                        waiting?.reject(unsent(outcome));
                    }
                };

                const parts = { shared: remember('shared'), mine: remember('mine') };

                // The real one would throw in here, so this one takes its place. It has only what's text...
                const storage = ({ get, keys, keep, size, isLeft }) => {
                    const texts = () => keys().filter((key) => typeof get(key) === 'string');
                    const getItem = (key) => {
                        const value = get(key);

                        return typeof value === 'string' ? value : null;
                    };
                    const setItem = (key, value) => {
                        const name = `${key}`;
                        const text = `${value}`;
                        const others = keys().filter((other) => other !== name);
                        const more = bytes(name) + bytes(JSON.stringify(text));

                        if (
                            !isKey(name) ||
                            bytes(JSON.stringify(text)) > MOST.value ||
                            size(others) + more > MOST.bytes ||
                            others.length >= MOST.entries
                        ) {
                            throw new DOMException(REASONS.Full, 'QuotaExceededError');
                        }

                        if (getItem(name) !== text || isLeft(name)) {
                            keep(name, text);
                        }
                    };
                    const removeItem = (key) => {
                        if (getItem(key) !== null) {
                            keep(`${key}`, null);
                        }
                    };
                    const target = Object.assign(Object.create(null), {
                        getItem,
                        setItem,
                        removeItem,
                        clear: () => texts().forEach(removeItem),
                        key: (index) => texts()[index] ?? null,
                        toString: () => '[object Storage]',
                    });

                    return new Proxy(target, {
                        get: (_, name) => {
                            if (name === 'length') {
                                return texts().length;
                            }

                            return typeof name === 'symbol' || name in target
                                ? target[name]
                                : (getItem(name) ?? undefined);
                        },
                        set: (_, name, value) => {
                            setItem(name, value);

                            return true;
                        },
                        deleteProperty: (_, name) => {
                            removeItem(name);

                            return true;
                        },
                        has: (_, name) => name in target || name === 'length' || getItem(name) !== null,
                        ownKeys: texts,
                        getOwnPropertyDescriptor: (_, name) => {
                            const value = typeof name === 'symbol' ? null : getItem(name);

                            return value === null
                                ? undefined
                                : { value, configurable: true, enumerable: true, writable: true };
                        },
                    });
                };

                const give = (name, value) =>
                    Object.defineProperty(window, name, {
                        value,
                        configurable: true,
                        enumerable: true,
                        writable: true,
                    });

                give('localStorage', storage(parts.mine));
                give(
                    'nanocrew',
                    Object.freeze({
                        shared: parts.shared.face,
                        mine: parts.mine.face,
                        get canSave() {
                            return canSave;
                        },
                        get me() {
                            return me;
                        },
                        send: offer,
                        get canSend() {
                            return canSend;
                        },
                    }),
                );

                const read = (data) => {
                    // An older answer may come after a newer one...
                    if (data && data.as_of >= readAt) {
                        readAt = data.as_of;
                        parts.shared.read(data.shared);
                        parts.mine.read(data.mine);
                    }
                };

                const hear = (event) => {
                    if (!isFromApp(event)) {
                        return;
                    }

                    const { data, saved, refused, version, reason } = event.data ?? {};
                    canSave = event.data?.canSave ?? canSave;
                    canSend = event.data?.canSend ?? canSend;
                    me = event.data?.me ? named(event.data.me) : me;
                    read(data);

                    if (event.data?.offered !== undefined) {
                        answer(event.data);
                    }

                    const save = sent.get(saved ?? refused);
                    sent.delete(saved ?? refused);

                    if (saved === undefined) {
                        save?.reject(failure(reason));
                    } else {
                        save?.resolve(version);
                    }
                };

                // Nobody else sees what goes wrong in here, so the page around it hears of that. Each once, and only
                // the first ones, which say the most. The app takes no more either, in actions::artifact_problems...
                const MOST_PROBLEMS = 20;
                const problems = new Set();
                const PARTS = {
                    script: 'Script',
                    link: 'Style',
                    img: 'Picture',
                    image: 'Picture',
                    input: 'Picture',
                };
                const report = (kind, says) => {
                    const problem = { kind, says: says.trim().slice(0, 300).toWellFormed() };
                    const name = JSON.stringify(problem);

                    if (problem.says && !problems.has(name) && problems.size < MOST_PROBLEMS) {
                        problems.add(name);
                        app.postMessage({ problem }, '*');
                    }
                };
                // Of an object only that it's one, because it may hold anything, and reading it may run anything...
                const words = (value) => {
                    if (value instanceof Error || value instanceof DOMException) {
                        return `${value.name}: ${value.message}`;
                    }

                    return typeof value === 'object' && value !== null ? '(an object)' : String(value);
                };
                // As it's written there, or the nano wouldn't find it, and never with where the app is...
                const addressOf = (part) =>
                    ['src', 'href', 'xlink:href'].map((name) => part.getAttribute(name)).find(Boolean);
                const missing = (part, address) =>
                    report(
                        'missing',
                        `${part}: ${/^(data|blob):/i.test(address) ? 'one from the code itself' : address}`,
                    );
                // Whatever goes wrong in here mustn't change what the artifact does...
                const quietly =
                    (tell) =>
                    (...given) => {
                        try {
                            tell(...given);
                        } catch {
                            // Then nobody hears of this one...
                        }
                    };

                const failed = quietly((event) => {
                    const { target } = event;

                    if (target !== window) {
                        const part = PARTS[target.localName];

                        if (part) {
                            missing(part, addressOf(target) ?? 'one without an address');
                        }
                    } else if (!`${event.message}`.startsWith('ResizeObserver loop')) {
                        // That one only says that something is drawn a moment later. A line is no help, because
                        // browsers count from the start of the script, and don't say which one it is. And how the
                        // artifact got in here is ours...
                        const says = event.message || words(event.error);
                        report('script', says.replace("Failed to execute 'write' on 'Document': ", ''));
                    }
                });
                const broken = quietly((event) => report('promise', words(event.reason)));
                const fontless = quietly((event) =>
                    event.fontfaces.forEach(({ family }) => missing('Font', family)),
                );
                // What a style or a script asks for has no element of its own that says so...
                const blocked = quietly(({ effectiveDirective, blockedURI }) => {
                    const part = { 'img-src': 'Picture', 'style-src-elem': 'Style', 'script-src-elem': 'Script' }[
                        effectiveDirective
                    ];
                    const isOurs = blockedURI.startsWith(`${location.origin}/`);
                    const hasElement = [...document.querySelectorAll('img, image, input, link, script')].some(
                        (one) => {
                            const address = addressOf(one);

                            return (
                                address &&
                                URL.canParse(address, document.baseURI) &&
                                new URL(address, document.baseURI).href.split('#')[0] === blockedURI
                            );
                        },
                    );

                    if (part && blockedURI.includes(':') && !hasElement) {
                        missing(part, isOurs ? new URL(blockedURI).pathname : blockedURI);
                    }
                });
                const say = console.error;
                const tell = quietly((...given) => report('console', given.map(words).join(' ')));
                console.error = (...given) => {
                    tell(...given);
                    say.apply(console, given);
                };

                // What they select in here can have a comment, and only the page around this one can take that. The
                // limits are in lib/comments.ts too...
                const AROUND = 60;
                let isPicking = 0;
                let hasPicked = false;
                const picked = () => {
                    clearTimeout(isPicking);
                    isPicking = setTimeout(
                        quietly(() => {
                            const selection = getSelection();
                            const quote = `${selection ?? ''}`.trim().slice(0, 1000);

                            if (quote && document.body) {
                                const range = selection.getRangeAt(0);
                                const before = document.createRange();
                                before.selectNodeContents(document.body);
                                const after = before.cloneRange();
                                before.setEnd(range.startContainer, range.startOffset);
                                after.setStart(range.endContainer, range.endOffset);
                                app.postMessage(
                                    {
                                        picked: {
                                            quote,
                                            before: `${before}`.slice(-AROUND),
                                            after: `${after}`.slice(0, AROUND),
                                        },
                                    },
                                    '*',
                                );
                            } else if (hasPicked) {
                                app.postMessage({ picked: null }, '*');
                            }

                            hasPicked = quote !== '';
                        }),
                        300,
                    );
                };

                addEventListener('message', (event) => {
                    if (!isFromApp(event) || typeof event.data?.source !== 'string') {
                        return;
                    }

                    canSave = event.data.canSave === true;
                    canSend = event.data.canSend === true;
                    me = named(event.data.me);
                    read(event.data.data);

                    // This takes away every listener, so the ones that stay come after it...
                    document.open();
                    addEventListener('click', follow);
                    addEventListener('submit', stay);
                    addEventListener('message', print);
                    addEventListener('message', hold);
                    addEventListener('message', hear);
                    addEventListener('selectionchange', picked, true);
                    // What fails to load says so only on its way down...
                    addEventListener('error', failed, true);
                    addEventListener('unhandledrejection', broken);
                    addEventListener('securitypolicyviolation', blocked);
                    document.fonts.addEventListener('loadingerror', fontless);
                    document.write(event.data.source);
                    document.close();
                });

                app.postMessage({ ready: true }, '*');
            })();
        </script>
    </head>
    <body></body>
</html>
"#;

/// What HTML that a nano made may do. `sandbox` without `allow-same-origin` gives it an origin of its own, so
/// it never gets to the app, its cookies or what it keeps. Libraries and fonts load from a few well-known
/// places, unless whoever runs the install turned that off, and nothing else does, and what gets out is in docs/architecture.md, under HTML.
/// Where it may go is up to the page around it (`frame-src` in `http::middleware`). `form-action` lets a
/// script handle a form that never gets sent.
fn policy(loads_libraries: bool) -> String {
    let from = |sites: &[&str]| {
        if loads_libraries {
            sites.join(" ")
        } else {
            String::new()
        }
    };

    format!(
        "sandbox allow-scripts allow-forms allow-modals; default-src 'none'; \
         script-src 'unsafe-inline' 'unsafe-eval' {}; style-src 'unsafe-inline' {}; font-src data: {}; \
         img-src data: blob:; media-src data: blob:; worker-src blob:; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
        from(SCRIPTS),
        from(STYLES),
        from(FONTS),
    )
}

/// The empty frame that shows HTML, in the app and on a shared page alike.
pub async fn show() -> laravel::Result<Response> {
    let policy = policy(libraries::may_load().await?);

    Ok(FRAME.with_headers([
        ("content-type", "text/html; charset=utf-8".to_owned()),
        ("content-security-policy", policy),
        // The places it loads from needn't know whose Nanocrew this is...
        ("referrer-policy", "no-referrer".to_owned()),
        ("x-dns-prefetch-control", "off".to_owned()),
    ]))
}
