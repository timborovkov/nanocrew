import { expect, test } from 'bun:test';

import { isReturnAddress } from '@/lib/chatgpt';

const PAGE = 'http://127.0.0.1:1455/auth/callback';

test('a whole return address can be used right away', () => {
    for (const address of [
        `${PAGE}?code=abc&state=def`,
        `  ${PAGE}?state=def&scope=openid&code=abc\n`,
        `${PAGE}?error=access_denied&state=def`,
        `${PAGE}?code=abc&state=def&iss=https%3A%2F%2Fauth.openai.com`,
        '127.0.0.1:1455/auth/callback?code=abc&state=def',
        'http://127.0.0.1:8080/auth/callback?code=abc&state=def',
    ]) {
        expect(isReturnAddress(address)).toBe(true);
    }
});

test('anything else waits for the button', () => {
    for (const text of [
        '',
        'abc',
        PAGE,
        `${PAGE}?code=abc`,
        `${PAGE}?state=def`,
        `${PAGE}?code=&state=def`,
        `${PAGE}?error=access_denied&state=abc${PAGE}?code=abc&state=def`,
        'http://127.0.0.1:1455/other?code=abc&state=def',
        'https://127.0.0.1:1455/auth/callback?code=abc&state=def',
        'http://127.0.0.1.example.com/auth/callback?code=abc&state=def',
        'http://127.0.0.1@example.com/auth/callback?code=abc&state=def',
        'https://auth.openai.com/oauth/authorize?state=def',
    ]) {
        expect(isReturnAddress(text)).toBe(false);
    }
});
