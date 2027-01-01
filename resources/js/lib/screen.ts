import type RFB from '@novnc/novnc';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';

import { oncePerFrame } from '@/lib/once-per-frame';
import type { Question } from '@/lib/types';

/** How a connection to a nano's screen ended. */
export interface Ending {
    /** It was fine, but nobody did anything for a while. */
    paused: boolean;
    /** Programs on the computer could see what someone does here, so they have to say yes to that first. */
    exposed?: boolean;
    /** There’s a desktop, and nobody has opened it since the computer started. */
    closed?: boolean;
    /** The computer may well be on, so it's worth trying again. */
    lost?: boolean;
    reason: string;
}

/** Which of a computer’s two screens. */
export type ScreenKind = 'browser' | 'desktop';

export interface ScreenOptions {
    nanoId: number;
    screen: ScreenKind;
    /** The subagent whose desktop it is, if it isn’t the nano’s. */
    subagentId?: number;
    /** Whether to use the screen, rather than only watch it. */
    control: boolean;
    /** Whether they said yes to that. */
    exposed?: boolean;
    onOpen: (screen: OpenScreen) => void;
    onEnd: (ending: Ending) => void;
    /** Whether what they pasted was short enough. */
    onPaste?: (fits: boolean) => void;
}

/** What a page can do with a screen that's open. */
export interface OpenScreen {
    /** Put text in the field that has the focus there. */
    paste: (text: string) => boolean;
    save: (name: string) => void;
    focus: () => void;
}

/** Whether all a nano waits for is that its owner uses its browser. */
export function wantsTakeover(asked: Question[]): boolean {
    return asked.length > 0 && asked.every(isTakeover);
}

/** Whether all it wants is a login, so the card has a form for that. */
export function wantsLogin(asked: Question[]): boolean {
    return asked.length === 1 && asked.every(isLoginRequest);
}

/** Whether all it wants is a yes to a payment, which has a card of its own. */
export function wantsToPay(asked: Question[]): boolean {
    return asked.length === 1 && asked.every(({ tool }) => tool === 'pay');
}

/** Whether a server wants to know something, which a plain yes can't answer. */
export function wantsAnswers(asked: Question[]): boolean {
    return asked.some(({ inquiry }) => Boolean(inquiry));
}

/** Whether there's something to do for its owner, rather than something to allow. */
export function needsHands(asked: Question[]): boolean {
    return (
        asked.length > 0 &&
        asked.every((question) => isTakeover(question) || isLoginRequest(question))
    );
}

export function isLoginRequest({ tool }: Pick<Question, 'tool'>): boolean {
    return tool === 'request_login';
}

export function isTakeover({ tool }: Pick<Question, 'tool'>): boolean {
    return tool === 'request_takeover';
}

export function screenAddress(
    {
        nanoId,
        screen,
        subagentId,
        control,
        exposed = false,
    }: Pick<ScreenOptions, 'nanoId' | 'screen' | 'subagentId' | 'control' | 'exposed'>,
    page: string,
): string {
    const address = new URL(`/nanos/${nanoId}/screen`, page);
    address.protocol = address.protocol.replace('http', 'ws');
    address.searchParams.set('screen', screen);
    address.searchParams.set('control', String(control));
    address.searchParams.set('exposed', String(exposed));

    if (subagentId !== undefined) {
        address.searchParams.set('subagent', String(subagentId));
    }

    return address.href;
}

export const DESKTOP_CLOSED: Ending = {
    paused: false,
    closed: true,
    reason: 'The desktop isn’t open.',
};

/** What `src/http/handlers/screens.rs` closes a connection with. */
export function endingOf({ code, reason }: Pick<CloseEvent, 'code' | 'reason'>): Ending {
    switch (code) {
        case 4000:
            return { paused: false, reason: reason || 'The screen couldn’t be shown.' };
        case 4001:
            return { paused: true, reason: 'Paused, because it was open for a while.' };
        case 4002:
            return {
                paused: false,
                exposed: true,
                reason: 'Programs on this computer can see what you type. A nano’s commands could read a password, and use the browser while you do. A newer computer image prevents that.',
            };
        case 4003:
            return DESKTOP_CLOSED;
        case 1000:
            return { paused: false, reason: 'The computer isn’t on any more.' };
        default:
            return { paused: false, lost: true, reason: 'The connection was lost.' };
    }
}

/** Hear why a connection ends, if that's too long for what it's closed with. It comes as text, which noVNC never gets. */
export function hearWhy(socket: WebSocket): () => string | undefined {
    let why: string | undefined;

    socket.addEventListener('message', (event: MessageEvent<unknown>) => {
        if (typeof event.data === 'string') {
            why = event.data;
            event.stopImmediatePropagation();
        }
    });

    return () => why;
}

const LONGEST_PAUSE = 60_000;

/** How long to wait before a page connects again, after it lost this many connections in a row. */
export function pauseAfter(losses: number): number {
    return Math.min(1000 * 2 ** Math.max(losses - 1, 0), LONGEST_PAUSE);
}

/** How many that is now. One that held for a while starts over. */
export function countLoss(losses: number, heldFor: number): number {
    return heldFor >= LONGEST_PAUSE ? 1 : losses + 1;
}

/**
 * How a connection to a screen ended, or nothing while it holds. One that was lost is made again by itself
 * while `wanted`, after a pause that grows.
 */
export function useEnding(wanted: boolean) {
    const [ending, setEnding] = useState<Ending | null>(null);
    const losses = useRef(0);
    const openedAt = useRef(Infinity);
    const isLost = wanted && ending?.lost === true;

    useEffect(() => {
        if (!isLost) {
            return undefined;
        }

        const again = setTimeout(() => setEnding(null), pauseAfter(losses.current));

        return () => clearTimeout(again);
    }, [isLost]);

    return {
        ending,
        retry: () => setEnding(null),
        opened: () => {
            openedAt.current = Date.now();
        },
        ended: (next: Ending) => {
            losses.current = countLoss(losses.current, Date.now() - openedAt.current);
            openedAt.current = Infinity;
            setEnding(next);
        },
    };
}

/** How many milliseconds of a frame a picture may take, so a lot that waited isn't drawn in one go. */
const SHARE = 6;

/**
 * Hand on what comes in once per frame, less often where drawing it takes long, and hardly while someone
 * types. A page in a nano's browser that moves changes the picture over a thousand times a second, and no
 * letter shows up until all of that is drawn. The computer sends less by itself when it hears back later.
 */
export function givePageTime(socket: WebSocket): void {
    let waiting: MessageEvent[] = [];
    let hear: ((event: MessageEvent) => void) | null = null;
    const handOn = oncePerFrame(() => {
        const end = performance.now() + SHARE;
        let count = 0;

        for (const event of waiting) {
            hear?.(event);
            count += 1;

            if (performance.now() > end) {
                break;
            }
        }

        waiting = waiting.slice(count);

        if (waiting.length > 0) {
            handOn();
        }
    });

    socket.addEventListener('message', (event) => {
        waiting.push(event);
        handOn();
    });
    socket.addEventListener('close', () => {
        waiting = [];
    });
    // That's where noVNC listens...
    Object.defineProperty(socket, 'onmessage', {
        get: () => hear,
        set: (listener: typeof hear) => {
            hear = listener;
        },
    });
}

/** Show a nano's screen in an element, until the returned function is called. */
export function openScreen(target: HTMLElement, options: ScreenOptions): () => void {
    let left = false;
    let closed = false;
    let close = () => {};

    const connect = ({ default: Client }: { default: typeof RFB }) => {
        if (left) {
            return;
        }

        const address = screenAddress(options, window.location.href);
        const socket = new WebSocket(address);
        const why = hearWhy(socket);

        // Someone who uses the screen types there, and has to see what they do at once...
        if (!options.control) {
            givePageTime(socket);
        }

        const client = new Client(target, socket);
        client.viewOnly = !options.control;
        client.scaleViewport = true;
        // The desktop's pointer is part of the picture, which comes a moment late. This one is where the hand is...
        client.showDotCursor = options.control && options.screen === 'desktop';
        client.background = 'transparent';

        const pasteThere = (text: string) => {
            const fits = fitsClipboard(text);

            if (fits) {
                paste(client, text);
            }

            options.onPaste?.(fits);

            return fits;
        };

        const pasted = (event: ClipboardEvent) => {
            // A field on the page itself takes its own...
            if (!(event.target instanceof HTMLInputElement)) {
                pasteThere(event.clipboardData?.getData('text') ?? '');
            }
        };

        client.addEventListener('connect', () =>
            options.onOpen({
                paste: pasteThere,
                save: (name) => save(client, name),
                focus: () => client.focus(),
            }),
        );
        socket.addEventListener('close', (event) => {
            closed = true;

            if (!left) {
                options.onEnd(endingOf({ code: event.code, reason: why() ?? event.reason }));
            }
        });

        if (options.control) {
            target.addEventListener('keydown', leavePasting, { capture: true });
            document.addEventListener('paste', pasted);
        }

        close = () => {
            target.removeEventListener('keydown', leavePasting, { capture: true });
            document.removeEventListener('paste', pasted);

            if (!closed) {
                client.disconnect();
            }
        };
    };

    import('@novnc/novnc').then(connect).catch(() => {
        if (!left) {
            options.onEnd({ paused: false, reason: 'The screen couldn’t be loaded.' });
        }
    });

    return () => {
        left = true;
        close();
    };
}

/** Let the browser paste, which says what's on the clipboard. The screen would swallow the keys. */
function leavePasting(event: KeyboardEvent): void {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.code === 'KeyV') {
        event.stopPropagation();
    }
}

const CONTROL = 0xffe3;
const HELD_ON_A_MAC = [0xffe7, 0xffe9, 0xffeb];

/** The most a screen takes, as `MaxCutText` of Xtigervnc. */
const MAX_CLIPBOARD_BYTES = 256 * 1024;

/** Whether a screen takes this. It leaves out what's longer without a word, and keeps what it had. */
export function fitsClipboard(text: string): boolean {
    // Each line ends with two characters there, and the text with one more...
    const sent = text.replaceAll(/\r\n|\r|\n/g, '\r\n');

    return new TextEncoder().encode(sent).length < MAX_CLIPBOARD_BYTES;
}

function paste(client: RFB, text: string): void {
    if (!text) {
        return;
    }

    client.clipboardPasteFrom(text);
    // Cmd is still down, and would make another shortcut of it...
    HELD_ON_A_MAC.forEach((key) => client.sendKey(key, null, false));
    client.sendKey(CONTROL, null, true);
    client.sendKey('v'.charCodeAt(0), null);
    client.sendKey(CONTROL, null, false);
}

function save(client: RFB, name: string): void {
    const link = document.createElement('a');
    link.href = client.toDataURL('image/png');
    link.download = name;
    link.click();
}

function onVisibility(changed: () => void): () => void {
    document.addEventListener('visibilitychange', changed);

    return () => document.removeEventListener('visibilitychange', changed);
}

/** Whether anyone can see this page. A screen nobody sees would keep its machine awake. */
export function usePageVisible(): boolean {
    return useSyncExternalStore(
        onVisibility,
        () => document.visibilityState === 'visible',
        () => false,
    );
}
