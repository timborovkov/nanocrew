import { expect, test } from 'bun:test';

import { canMakePictures, wherePicturesGo } from '@/lib/picture-models';

test('only some providers make pictures', () => {
    expect(canMakePictures({ provider: 'open_router' })).toBe(true);
    expect(canMakePictures({ provider: 'compatible' })).toBe(true);
    expect(canMakePictures({ provider: 'anthropic' })).toBe(false);
    expect(canMakePictures({ provider: 'chat_gpt' })).toBe(true);
});

test('says who gets it and what it costs', () => {
    const gemini = wherePicturesGo(
        { provider: 'gemini', label: 'Google Gemini' },
        'gemini-nano-banana-3',
    );
    expect(gemini).toContain('goes to Google Gemini. A picture costs about 3 cents');
    expect(gemini).toContain('one request gets 10 at most');

    const router = wherePicturesGo({ provider: 'open_router', label: 'OpenRouter' }, 'a/b');
    expect(router).toContain('don’t train on it');
    expect(router).toContain('OpenRouter lists what it costs');

    const own = wherePicturesGo({ provider: 'compatible', label: 'nas.local' }, 'flux');
    expect(own).toContain('doesn’t count towards your spending limit');

    const plan = wherePicturesGo({ provider: 'chat_gpt', label: 'ChatGPT' }, 'gpt-image-2');
    expect(plan).toContain('limits of your plan');
    expect(plan).not.toContain('costs');
});
