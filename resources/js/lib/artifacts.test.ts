import { describe, expect, test } from 'bun:test';

import {
    alone,
    asImage,
    besideChat,
    fileName,
    fullScreen,
    kindsIn,
    withPictures,
} from '@/lib/artifacts';

test('a source gets its pictures, and nothing else changes', () => {
    const key = 'a1'.repeat(16);
    const source = `<img src="picture:${key}"><p>picture:${key}b picture:${'b'.repeat(32)} picture:x</p>`;

    expect(withPictures(source, { [key]: 'data:image/png;base64,$&' })).toBe(
        source.replace(`"picture:${key}"`, () => '"data:image/png;base64,$&"'),
    );
});

describe('the name of a file', () => {
    test('ends in what it is', () => {
        expect(fileName('Letter', 'document', null)).toBe('Letter.md');
        expect(fileName('Cup', 'drawing', null)).toBe('Cup.svg');
        expect(fileName('Slides', 'html', null)).toBe('Slides.html');
        expect(fileName('Gone', 'code', 'constructor')).toBe('Gone.txt');
        expect(fileName('Backup', 'code', 'python')).toBe('Backup.py');
        expect(fileName('Backup', 'code', 'css')).toBe('Backup.css');
        expect(fileName('Backup', 'code', 'something odd')).toBe('Backup.txt');
        expect(fileName('Backup', 'code', null)).toBe('Backup.txt');
        expect(fileName('backup.PY', 'code', 'python')).toBe('backup.py');
    });

    test('is one that every system takes', () => {
        expect(fileName('../a/b: "c"?\u202E\n', 'document', null)).toBe('a b c.md');
        expect(fileName('...', 'document', null)).toBe('Document.md');
        expect(fileName('é'.repeat(200), 'document', null)).toBe(`${'é'.repeat(80)}.md`);
    });
});

test('a drawing is an image, whatever is in it', () => {
    const address = asImage('<svg onload="a()">#%\uD800</svg>');

    expect(address).toStartWith('data:image/svg+xml;charset=utf-8,');
    expect(address).not.toMatch(/[<>"#]/);
    expect(decodeURIComponent(address)).toEndWith('<svg onload="a()">#%\uFFFD</svg>');
});

test('an artifact has an address beside its chat and one of its own', () => {
    expect(besideChat('/nanos/1', 2)).toBe('/nanos/1?artifact=2');
    expect(besideChat('/chats/4?subagent=9', 2, 3)).toBe('/chats/4?artifact=2&revision=3');
    expect(fullScreen(2)).toBe('/pages/2');
    expect(fullScreen(2, 3)).toBe('/pages/2?revision=3');
});

test('only the kinds there are can be chosen', () => {
    const kinds = kindsIn([{ kind: 'code' }, { kind: 'page' }, { kind: 'code' }]);

    expect(kinds.map(({ label }) => label)).toEqual(['Page', 'Code']);
});

describe('HTML in a file of its own', () => {
    test('runs without a place to save or a nano, and still looks as it did', async () => {
        const source =
            '<!-- a --><!DOCTYPE html>\n<html lang="en"><script>nanocrew.canSave</script>';
        const file = alone(source);
        expect(file).toStartWith('<!-- a --><!DOCTYPE html>\n<meta charset="utf-8"><script>');
        expect(file).toEndWith('<html lang="en"><script>nanocrew.canSave</script>');
        expect(alone('<script>localStorage.a = 1</script>')).not.toContain('nanocrew');

        const [, script = ''] = /<script>([^]*?)<\/script>/.exec(file) ?? [];
        const window: {
            nanocrew?: {
                canSave: boolean;
                shared: Record<string, () => unknown>;
                canSend: boolean;
                send: () => unknown;
            };
        } = {};
        // eslint-disable-next-line no-implied-eval
        (new Function('window', script) as (given: object) => void)(window);
        const { canSave, shared, canSend, send } = window.nanocrew ?? {};
        expect([canSave, shared?.get?.(), shared?.all?.()]).toEqual([false, undefined, {}]);
        await expect(shared?.set?.()).rejects.toMatchObject({ name: 'ReadOnly' });
        expect(canSend).toBe(false);
        await expect(send?.()).rejects.toMatchObject({ name: 'ReadOnly' });
    });
});
