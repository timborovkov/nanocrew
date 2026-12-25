import { spyOn } from 'bun:test';

import { router } from '@inertiajs/react';

interface Options {
    path?: string;
    agent?: string;
    /** What media queries say yes to. */
    media?: string[];
}

class Store {
    private readonly items = new Map<string, string>();
    getItem = (name: string) => this.items.get(name) ?? null;
    setItem = (name: string, value: string) => void this.items.set(name, value);
    removeItem = (name: string) => void this.items.delete(name);
}

/** As much of a browser as the parts of the app outside React need, for tests. */
export function fakeBrowser({ path = '/nanos/1', agent = 'Android', media = [] }: Options = {}) {
    /** What the page told its worker. */
    const told: unknown[] = [];
    /** What's on the page, by selector. */
    const parts = new Map<string, unknown>();
    const address = new URL(path, 'https://nanocrew.test');
    const location = {
        href: address.href,
        pathname: address.pathname,
        reloads: 0,
        reload() {
            this.reloads += 1;
        },
    };
    const controller = {
        answer: undefined as unknown,
        postMessage(message: unknown, [port]: MessagePort[] = []) {
            told.push(structuredClone(message));
            port?.postMessage(this.answer);
        },
    };
    const inCharge: { controller: typeof controller | null } = { controller };
    const serviceWorker = Object.assign(new EventTarget(), inCharge, {
        register: () => Promise.resolve(),
        getRegistration: () => Promise.resolve({ active: controller }),
    });
    const document = Object.assign(new EventTarget(), {
        documentElement: { dataset: {} },
        querySelector: (selector: string) => parts.get(selector) ?? null,
    });
    const globals = {
        window: Object.assign(new EventTarget(), {
            location,
            history: { state: null },
        }),
        document,
        matchMedia: (query: string) => ({ matches: media.some((name) => query.includes(name)) }),
        navigator: { userAgent: agent, serviceWorker },
        localStorage: new Store(),
        sessionStorage: new Store(),
    };
    const before = Object.keys(globals).map(
        (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const,
    );
    const visit = spyOn(router, 'visit').mockImplementation(() => undefined);

    for (const [name, value] of Object.entries(globals)) {
        Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
    }

    return {
        ...globals,
        location,
        controller,
        serviceWorker,
        told,
        parts,
        visit,
        /** Something Inertia says. */
        say: (name: string, detail: object) =>
            document.dispatchEvent(new CustomEvent(`inertia:${name}`, { detail })),
        /** What the page answers its worker. */
        ask: (data: unknown) => {
            const answers: unknown[] = [];
            const ports = [{ postMessage: (answer: unknown) => answers.push(answer) }];
            serviceWorker.dispatchEvent(Object.assign(new Event('message'), { data, ports }));

            return answers[0];
        },
        close: () => {
            visit.mockRestore();

            for (const [name, old] of before) {
                if (old) {
                    Object.defineProperty(globalThis, name, old);
                } else {
                    Reflect.deleteProperty(globalThis, name);
                }
            }
        },
    };
}
