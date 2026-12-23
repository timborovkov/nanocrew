import type RFB from '@novnc/novnc';
import { useSyncExternalStore } from 'react';

import type { Question } from '@/lib/types';

/** How a connection to a nano's screen ended. */
export interface Ending {
    /** It was fine, but nobody did anything for a while. */
    paused: boolean;
    /** Programs on the computer could see what someone does here, so they have to say yes to that first. */
    exposed?: boolean;
    reason: string;
}

export interface ScreenOptions {
    nanoId: number;
    /** Whether to use the screen, rather than only watch it. */
    control: boolean;
    /** Whether they said yes to that. */
    exposed?: boolean;
    onOpen: (screen: OpenScreen) => void;
    onEnd: (ending: Ending) => void;
}

/** What a page can do with a screen that's open. */
export interface OpenScreen {
    /** Put text in the field that has the focus there. */
    paste: (text: string) => void;
    save: (name: string) => void;
    focus: () => void;
}

/** Whether all a nano waits for is that its owner uses its browser. */
export function wantsTakeover(asked: Question[]): boolean {
    return asked.length > 0 && asked.every(isTakeover);
}

export function isTakeover({ tool }: Pick<Question, 'tool'>): boolean {
    return tool === 'request_takeover';
}

export function screenAddress(
    { nanoId, control, exposed = false }: Pick<ScreenOptions, 'nanoId' | 'control' | 'exposed'>,
    page: string,
): string {
    const address = new URL(`/nanos/${nanoId}/screen`, page);
    address.protocol = address.protocol.replace('http', 'ws');
    address.searchParams.set('control', String(control));
    address.searchParams.set('exposed', String(exposed));

    return address.href;
}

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
        case 1000:
            return { paused: false, reason: 'The computer was turned off.' };
        default:
            return { paused: false, reason: 'The connection was lost.' };
    }
}

/** Show a nano's screen in an element, until the returned function is called. */
export function openScreen(target: HTMLElement, options: ScreenOptions): () => void {
    let left = false;
    let close = () => {};

    const connect = ({ default: Client }: { default: typeof RFB }) => {
        if (left) {
            return;
        }

        const address = screenAddress(options, window.location.href);
        const socket = new WebSocket(address);
        const client = new Client(target, socket);
        client.viewOnly = !options.control;
        client.scaleViewport = true;
        client.background = 'transparent';

        const pasted = (event: ClipboardEvent) => {
            // A field on the page itself takes its own...
            if (!(event.target instanceof HTMLInputElement)) {
                paste(client, event.clipboardData?.getData('text') ?? '');
            }
        };

        client.addEventListener('connect', () =>
            options.onOpen({
                paste: (text) => paste(client, text),
                save: (name) => save(client, name),
                focus: () => client.focus(),
            }),
        );
        socket.addEventListener('close', (event) => {
            if (!left) {
                options.onEnd(endingOf(event));
            }
        });

        if (options.control) {
            target.addEventListener('keydown', leavePasting, { capture: true });
            document.addEventListener('paste', pasted);
        }

        close = () => {
            target.removeEventListener('keydown', leavePasting, { capture: true });
            document.removeEventListener('paste', pasted);
            client.disconnect();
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
