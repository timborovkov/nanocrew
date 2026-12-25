import type { Microphone } from '@/lib/recorder';
import { capture } from '@/lib/live-sound';
import type { Speaker } from '@/lib/live-sound';

/** Something that was said in a talk. */
export interface Line {
    by_nano: boolean;
    text: string;
}

/** What the server says beside the sound. */
type Message =
    | { type: 'ready' }
    | { type: 'item'; id: string }
    | { type: 'hush' }
    | ({ type: 'line' } & Line)
    | { type: 'end'; problem: string | null };

interface Events {
    onReady: () => void;
    /** They began to speak, so the nano is silent now. */
    onInterrupted: () => void;
    onLine: (line: Line) => void;
    onEnd: (problem?: string) => void;
}

interface TalkOptions {
    chat: string;
    /** Where they've just read that their voice goes. */
    told?: string;
    microphone: Microphone;
    speaker: Speaker;
}

/** An open line to the model that speaks for a nano. */
export interface LiveTalk {
    /** They've heard enough of what it's saying. */
    interrupt: () => void;
    close: () => void;
}

const LOST = 'The connection was lost, so the voice chat ended. Start it again to go on.';
const NO_SOUND = 'Your browser can’t pass on the sound, so this voice chat doesn’t work here.';
/** How long its last words may still play once it's over, in milliseconds. */
const LAST_WORDS = 15_000;

/** The address of a talk. `told` is where they've just read that their voice goes. */
export function talkAddress(chat: string, told: string | undefined, page: string): string {
    const address = new URL(`${chat}/talk`, page);

    address.protocol = address.protocol.replace('http', 'ws');

    if (told) {
        address.searchParams.set('told', told);
    }

    return address.href;
}

/** Talk through the server until either side ends it. Nothing more is heard of it once it's closed. */
export function openTalk(
    { chat, told, microphone, speaker }: TalkOptions,
    { onReady, onInterrupted, onLine, onEnd }: Events,
): LiveTalk {
    const socket = new WebSocket(talkAddress(chat, told, location.href));
    let isOver = false;
    /** Only its last words are still to be heard. */
    let isEnding = false;
    let stopCapture: (() => void) | undefined;

    socket.binaryType = 'arraybuffer';

    function stop() {
        isOver = true;
        stopCapture?.();
        socket.close();
    }

    function end(problem?: string) {
        if (!isOver) {
            stop();
            onEnd(problem);
        }
    }

    function hush() {
        for (const heard of speaker.hush()) {
            tell({ type: 'played', ...heard });
        }
    }

    function tell(message: object) {
        if (socket.readyState === WebSocket.OPEN) {
            socket.send(JSON.stringify(message));
        }
    }

    async function listen() {
        try {
            const stopIt = await capture(microphone.stream, (sound) => {
                if (socket.readyState === WebSocket.OPEN) {
                    socket.send(sound);
                }
            });

            if (isOver) {
                stopIt();

                return;
            }

            stopCapture = stopIt;
            onReady();
        } catch {
            end(NO_SOUND);
        }
    }

    function read(message: Message) {
        switch (message.type) {
            case 'ready':
                void listen();
                break;
            case 'item':
                speaker.begin(message.id);
                break;
            case 'hush':
                hush();
                onInterrupted();
                break;
            case 'line':
                onLine({ by_nano: message.by_nano, text: message.text });
                break;
            case 'end':
                isEnding = true;
                stopCapture?.();
                stopCapture = undefined;
                setTimeout(
                    () => end(message.problem ?? undefined),
                    Math.min(speaker.remaining(), LAST_WORDS),
                );
        }
    }

    socket.addEventListener('message', ({ data }: MessageEvent<string | ArrayBuffer>) => {
        if (isOver) {
            return;
        }

        if (typeof data === 'string') {
            read(JSON.parse(data) as Message);
        } else {
            speaker.add(data);
        }
    });
    socket.addEventListener('close', () => !isEnding && end(LOST));

    return {
        interrupt: () => {
            hush();
            tell({ type: 'enough' });
        },
        close: stop,
    };
}
