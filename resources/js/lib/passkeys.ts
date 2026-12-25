import { keyBytes } from '@/lib/push';

/** Whether passkeys work where this page is open, and if not, why. */
export type PasskeySupport = 'ready' | 'unnamed' | 'elsewhere' | 'missing';

/** What the server says about each passkey a browser may use, or shouldn't make again. */
interface Known {
    type: 'public-key';
    id: string;
    transports: AuthenticatorTransport[];
}

/** What the server wants of a new passkey, with its bytes as text. */
export interface NewPasskey {
    rp: PublicKeyCredentialRpEntity;
    user: { id: string; name: string; displayName: string };
    challenge: string;
    pubKeyCredParams: PublicKeyCredentialParameters[];
    timeout: number;
    excludeCredentials: Known[];
    authenticatorSelection: AuthenticatorSelectionCriteria;
    attestation: AttestationConveyancePreference;
}

/** The same for one that's there already. */
export interface PasskeyRequest {
    rpId: string;
    challenge: string;
    timeout: number;
    allowCredentials: Known[];
    userVerification: UserVerificationRequirement;
}

/** What goes back to the server. */
export type MadePasskey = {
    name: string;
    client_data: string;
    attestation: string;
    transports: string[];
};

export type PasskeyAnswer = {
    id: string;
    client_data: string;
    authenticator_data: string;
    signature: string;
    user_handle: string | null;
};

/** `origin` is the server's own address, if passkeys can work there at all. */
export function passkeySupport(origin: string | null): PasskeySupport {
    if (origin === null) {
        return 'unnamed';
    }

    if (window.location.origin !== origin) {
        return 'elsewhere';
    }

    return window.isSecureContext && 'PublicKeyCredential' in window ? 'ready' : 'missing';
}

/** Have this device make a passkey. Nothing comes back if it can't tell what it made. */
export async function makePasskey(
    options: NewPasskey,
    name: string,
    signal: AbortSignal,
): Promise<MadePasskey> {
    const made = await navigator.credentials.create({
        signal,
        publicKey: {
            ...options,
            challenge: keyBytes(options.challenge),
            user: { ...options.user, id: keyBytes(options.user.id) },
            excludeCredentials: options.excludeCredentials.map(withBytes),
        },
    });
    const response = (made as PublicKeyCredential).response as AuthenticatorAttestationResponse;

    return {
        name,
        client_data: webSafe(response.clientDataJSON),
        attestation: webSafe(response.attestationObject),
        // Older browsers don't say...
        transports: response.getTransports?.() ?? [],
    };
}

/** Have someone choose a passkey, and show their device that it's them. */
export async function askForPasskey(
    options: PasskeyRequest,
    signal: AbortSignal,
): Promise<PasskeyAnswer> {
    const chosen = (await navigator.credentials.get({
        signal,
        publicKey: {
            ...options,
            challenge: keyBytes(options.challenge),
            allowCredentials: options.allowCredentials.map(withBytes),
        },
    })) as PublicKeyCredential;
    const response = chosen.response as AuthenticatorAssertionResponse;

    return {
        id: webSafe(chosen.rawId),
        client_data: webSafe(response.clientDataJSON),
        authenticator_data: webSafe(response.authenticatorData),
        signature: webSafe(response.signature),
        user_handle: response.userHandle && webSafe(response.userHandle),
    };
}

function withBytes(known: Known): PublicKeyCredentialDescriptor {
    return { ...known, id: keyBytes(known.id) };
}

/** Bytes as text the way the server reads them. */
export function webSafe(bytes: ArrayBuffer): string {
    const text = Array.from(new Uint8Array(bytes), (byte) => String.fromCharCode(byte)).join('');

    return btoa(text).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
}

/** What to say when a browser gave no passkey. It doesn't tell why, or a site could learn who has one. */
export function whyNoPasskey(error: unknown): string {
    const name = error instanceof Error ? error.name : '';

    if (name === 'NotAllowedError' || name === 'AbortError') {
        return 'That was cancelled, took too long, or there’s no passkey for it here.';
    }

    if (name === 'InvalidStateError') {
        return 'This device already has one of your passkeys.';
    }

    return 'That didn’t work. Try again in a moment.';
}
