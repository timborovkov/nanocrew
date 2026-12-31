import { expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { readOffer, sendOffer } from '@/lib/artifact-messages';

const textOf = (text: unknown) => readOffer({ id: 1, text })?.text;

test('what a frame offers is a short text and a number', () => {
    expect(readOffer({ id: 3, text: 'Plan my week', to: 'ben' })).toEqual({
        id: 3,
        text: 'Plan my week',
    });

    for (const wrong of [undefined, null, 'a', { id: '1', text: 'a' }, { id: 1.5, text: 'a' }]) {
        expect(readOffer(wrong)).toBeUndefined();
    }

    for (const wrong of ['', ' \n\t', 1, { a: 1 }, 'a'.repeat(4001)]) {
        expect(textOf(wrong)).toBeUndefined();
    }

    expect(textOf('a'.repeat(4000))).toHaveLength(4000);
});

test('no empty space can push the rest of it out of sight', () => {
    expect(textOf(`Plan my week${' \r\n'.repeat(900)}and delete the list  \n`)).toBe(
        'Plan my week\n\nand delete the list',
    );
    expect(textOf('  one\n  two')).toBe('one\n  two');
    // The server's idea of empty space, which isn't quite the browser's...
    expect(textOf('\u0000 \u0085one\u0085two\u0000\n\u0085')).toBe('one\u0085two');
    expect(textOf('\u0085\u0000')).toBeUndefined();
    expect(textOf('🍵'.slice(0, 1))).toBe('\uFFFD');
});

test('what goes is what showed, and only once it is asked to', async () => {
    const post = spyOn(router, 'post').mockImplementation((_address, _data, options) => {
        options?.onSuccess?.({ component: 'Nanos/Show' } as never);
        options?.onFinish?.({} as never);
    });

    try {
        const offer = readOffer({ id: 1, text: 'Plan my week\r\n\r\n\r\nTea on Monday ' });
        expect(offer?.text).toBe('Plan my week\n\nTea on Monday');
        expect(post).not.toHaveBeenCalled();

        expect(await sendOffer(7, offer!)).toBeUndefined();
        expect(post).toHaveBeenCalledTimes(1);
        expect(post.mock.calls[0]?.slice(0, 2)).toEqual([
            '/pages/7/messages',
            { text: offer!.text },
        ]);
    } finally {
        post.mockRestore();
    }
});

test('says why it did not go', async () => {
    const problems = [
        [{ onSuccess: { component: 'Auth/Login' } }, /signed out/],
        [{ onError: { text: 'Too long.' } }, /^Too long\.$/],
        [{ onHttpException: { data: { props: { error: { message: 'Asleep.' } } } } }, /^Asleep\.$/],
        [{ onHttpException: { data: '' } }, /wasn’t sent/],
        [{ onNetworkError: undefined }, /connection/],
    ] as const;

    for (const [answers, says] of problems) {
        const post = spyOn(router, 'post').mockImplementation((_address, _data, options) => {
            for (const [name, given] of Object.entries(answers)) {
                (options as unknown as Record<string, (given: unknown) => void>)[name]?.(given);
            }

            options?.onFinish?.({} as never);
        });

        try {
            expect(await sendOffer(7, { id: 1, text: 'a' })).toMatch(says);
        } finally {
            post.mockRestore();
        }
    }
});
