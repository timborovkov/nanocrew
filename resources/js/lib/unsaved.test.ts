import { afterEach, expect, spyOn, test } from 'bun:test';

import type { ReloadOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';

import { reloadUnsaved, watchLeaving } from '@/lib/unsaved';

type Listener = (event: { detail: object }) => void;

const listeners = new Map<string, Listener>();
const on = spyOn(router, 'on').mockImplementation(((name: string, listener: Listener) => {
    listeners.set(name, listener);

    return () => undefined;
}) as never);
const reload = spyOn(router, 'reload').mockImplementation(() => undefined);
const remember = spyOn(router, 'remember').mockImplementation(() => undefined);
const visit = spyOn(router, 'visit').mockImplementation(() => undefined);

watchLeaving();
on.mockRestore();

const page = (component: string) => ({ component }) as never;
const say = (name: string, detail: object) => listeners.get(name)?.({ detail });
const leave = (isAsync = false) => say('before', { visit: { async: isAsync } });

/** Load again, and have the server answer with this page. */
function load(component: string): ReloadOptions {
    reloadUnsaved({ only: ['chat'] });
    const options = reload.mock.lastCall?.[0] ?? {};

    options.onBeforeUpdate?.(page(component));
    say('beforeUpdate', { page: page(component) });
    void options.onSuccess?.(page(component));

    return options;
}

afterEach(() => {
    leave();
    [reload, remember, visit].forEach((mock) => mock.mockClear());
});

test('a page isn’t saved each time some of it loads again, but once as they leave', () => {
    say('navigate', { page: page('Nanos/Show') });

    // Inertia only leaves out saving it with this...
    expect(load('Nanos/Show').preserveUrl).toBe(true);
    load('Nanos/Show');
    leave(true);
    expect(remember).not.toHaveBeenCalled();

    leave();
    leave();
    expect(remember).toHaveBeenCalledTimes(1);
    expect(visit).not.toHaveBeenCalled();
});

test('another page than the one they’re on gets its own address', () => {
    globalThis.window ??= {} as never;
    Object.assign(window, { location: { href: 'http://localhost/nanos/1' } });
    say('navigate', { page: page('Nanos/Show') });

    load('Auth/Login');

    expect(visit).toHaveBeenCalledWith('http://localhost/nanos/1', { replace: true });
});
