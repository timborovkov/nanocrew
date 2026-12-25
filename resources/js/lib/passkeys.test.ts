import { afterEach, expect, test } from 'bun:test';

import { askForPasskey, makePasskey, passkeySupport, webSafe, whyNoPasskey } from '@/lib/passkeys';
import type { NewPasskey } from '@/lib/passkeys';
import { keyBytes } from '@/lib/push';

const { signal } = new AbortController();
const page = globalThis as unknown as Record<string, unknown>;
const { window: realWindow, navigator: realNavigator } = globalThis;

function open(origin: string, more = {}) {
    page.window = {
        location: { origin },
        isSecureContext: true,
        PublicKeyCredential: {},
        ...more,
    };
}

function withDevice(credentials: object) {
    Object.defineProperty(globalThis, 'navigator', { value: { credentials }, configurable: true });
}

afterEach(() => {
    page.window = realWindow;
    Object.defineProperty(globalThis, 'navigator', { value: realNavigator, configurable: true });
});

test('passkeys only work at the server’s own address, in a browser that has them', () => {
    open('https://nanos.example.com');
    expect(passkeySupport('https://nanos.example.com')).toBe('ready');
    expect(passkeySupport('https://other.example.com')).toBe('elsewhere');
    expect(passkeySupport(null)).toBe('unnamed');

    open('https://nanos.example.com', { isSecureContext: false });
    expect(passkeySupport('https://nanos.example.com')).toBe('missing');

    page.window = {
        location: { origin: 'https://nanos.example.com' },
        isSecureContext: true,
    };
    expect(passkeySupport('https://nanos.example.com')).toBe('missing');
});

test('bytes survive the way there and back', () => {
    const bytes = Uint8Array.from({ length: 256 }, (_, index) => index);

    expect(webSafe(bytes.buffer)).not.toMatch(/[+/=]/);
    expect([...keyBytes(webSafe(bytes.buffer))]).toEqual([...bytes]);
    expect(webSafe(new ArrayBuffer(0))).toBe('');
});

test('a device gets bytes, and its answer goes back as text', async () => {
    const [one, two] = [new Uint8Array([1]).buffer, new Uint8Array([2]).buffer];
    let asked: CredentialRequestOptions = {};

    withDevice({
        get: (options: CredentialRequestOptions) => {
            asked = options;

            return Promise.resolve({
                rawId: one,
                response: {
                    clientDataJSON: two,
                    authenticatorData: one,
                    signature: two,
                    userHandle: null,
                },
            });
        },
    });

    const answer = await askForPasskey(
        {
            rpId: 'localhost',
            challenge: 'AQ',
            timeout: 1,
            allowCredentials: [{ type: 'public-key', id: 'Ag', transports: ['usb'] }],
            userVerification: 'required',
        },
        signal,
    );

    expect([...(asked.publicKey?.challenge as Uint8Array)]).toEqual([1]);
    expect([...(asked.publicKey?.allowCredentials?.[0]?.id as Uint8Array)]).toEqual([2]);
    expect(answer).toEqual({
        id: 'AQ',
        client_data: 'Ag',
        authenticator_data: 'AQ',
        signature: 'Ag',
        user_handle: null,
    });
});

test('an older browser that doesn’t know how it reaches a device can still make one', async () => {
    withDevice({
        create: () =>
            Promise.resolve({
                response: {
                    clientDataJSON: new ArrayBuffer(1),
                    attestationObject: new ArrayBuffer(1),
                },
            }),
    });

    const options = {
        challenge: 'AQ',
        user: { id: 'AQ', name: '', displayName: '' },
        excludeCredentials: [],
    } as unknown as NewPasskey;

    expect(await makePasskey(options, 'Key ring', signal)).toEqual({
        name: 'Key ring',
        client_data: 'AA',
        attestation: 'AA',
        transports: [],
    });
});

test('someone who closes the prompt isn’t told that something broke', () => {
    expect(whyNoPasskey(new DOMException('', 'NotAllowedError'))).toContain('cancelled');
    expect(whyNoPasskey(new DOMException('', 'InvalidStateError'))).toContain('already');
    expect(whyNoPasskey(new TypeError('x'))).toContain('Try again');
    expect(whyNoPasskey(undefined)).toContain('Try again');
});
