import { expect, test } from 'bun:test';

import type { HttpRequestConfig, HttpResponse } from '@inertiajs/core';

import { createParts } from '@/lib/parts';

const ask = (only?: string, method = 'get') =>
    ({
        method,
        url: '/nanos/1',
        headers: only ? { 'X-Inertia-Partial-Data': only } : {},
    }) as HttpRequestConfig;
const answer = (props: object, parts?: object): HttpResponse => ({
    status: 200,
    data: JSON.stringify({ component: 'Nanos/Show', props, ...(parts && { parts }) }),
    headers: parts ? { 'x-parts': '1' } : {},
});
const pageOf = ({ data }: HttpResponse) =>
    data as unknown as { props: { chat: { entries: object[]; working: boolean } } };
const named = (config: HttpRequestConfig) => config.headers?.['X-Parts'];

test('a page names what it has, and gets that back where the server left it out', () => {
    const { name, restore } = createParts();
    const [first, second] = [{ key: 'a' }, { key: 'b' }];

    expect(named(name(ask('chat,nanos')))).toBe('none');

    const before = pageOf(
        restore(
            answer(
                { chat: { entries: [first, 1], working: true } },
                { chat: { entries: ['aaaaaaaa', null] } },
            ),
        ),
    );
    expect(before).toEqual({
        component: 'Nanos/Show',
        props: { chat: { entries: [first, 1], working: true } },
    } as never);
    expect(named(name(ask('chat,nanos')))).toBe('aaaaaaaa');
    expect(named(name(ask('nanos')))).toBe('none');

    const { props } = pageOf(
        restore(
            answer(
                { chat: { entries: [null, second], working: false } },
                { chat: { entries: ['aaaaaaaa', 'bbbbbbbb'] } },
            ),
        ),
    );
    expect(props.chat).toEqual({ entries: [first, second], working: false });
    // The very same one, so nothing is drawn again...
    expect(props.chat.entries[0]).toBe(before.props.chat.entries[0]);
    expect(named(name(ask('chat')))).toBe('aaaaaaaabbbbbbbb');
});

test('a whole prop can be one part', () => {
    const { restore } = createParts();

    restore(answer({ about: 'long' }, { about: 'aaaaaaaa' }));

    expect(pageOf(restore(answer({ about: null }, { about: 'aaaaaaaa' }))).props).toEqual({
        about: 'long',
    } as never);
});

test('other requests and answers stay as they are', () => {
    const { name, restore } = createParts();
    const whole = answer({ chat: null });

    expect(named(name(ask()))).toBeUndefined();
    expect(named(name(ask('chat', 'post')))).toBeUndefined();
    expect(restore(whole)).toBe(whole);
});

test('a page only names as many as a proxy lets through', () => {
    const { name, restore } = createParts();
    const names = Array.from({ length: 2000 }, (_, index) => String(index).padStart(8, '0'));

    restore(answer({ chat: names.map((key) => ({ key })) }, { chat: names }));

    const sent = named(name(ask('chat')));
    expect(sent).toHaveLength(5600);
    expect(String(sent).endsWith('00001999')).toBe(true);
});
