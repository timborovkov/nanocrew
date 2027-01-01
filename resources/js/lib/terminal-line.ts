/** Which terminal a page means. When it comes back, also how much it has of what that said, in bytes. */
export interface Which {
    id: string;
    had?: { got: number; drawn: number };
}

export interface LineOptions {
    address: (which: Which) => string;
    /** The first thing it says is there. */
    onOpen: () => void;
    /** The page can say how large it is. */
    onConnect: () => void;
    /** Something to show. Call `drew` once that's drawn. */
    onSaid: (said: Uint8Array, drew: () => void) => void;
    /** The connection is lost, or there again. The terminal goes on meanwhile. */
    onAway: (isAway: boolean) => void;
    onEnd: (event: Pick<CloseEvent, 'code' | 'reason'>, wasOpen: boolean) => void;
    /** Have it look whenever the connection may have changed. Returns how to stop that. */
    hints: (look: () => void) => () => void;
}

/** A page's connection to its terminal, which can be lost and made again. */
export interface Line {
    /** What's typed while the connection is lost goes nowhere, because nobody sees what it would do. */
    type: (typed: Uint8Array) => void;
    tell: (what: Told) => void;
    /** Close it, which ends the terminal. */
    close: () => void;
}

type Told = 'asks' | { resize: [number, number] } | { read: number };

/** For `src/http/handlers/terminals.rs`, which waits for the page to come back then. */
const COMES_BACK = 4010;
const LOST = { code: 1006, reason: '' };

/** A browser can take minutes to notice that a connection is gone, so the page asks. */
const ASK_EVERY = 20_000;
const ANSWERS_WITHIN = 10_000;
/** As long as the server waits. */
const GIVE_UP_AFTER = 10 * 60_000;
/** So small that one gets through within `ANSWERS_WITHIN` on a slow connection too. */
const PIECE_BYTES = 16 * 1024;
/** What the server answers to `asks`. */
const HERE = 'here';
const PAUSES = [500, 1000, 2000, 4000, 8000];

/** What someone typed or pasted, in pieces. */
export function piecesOf(typed: Uint8Array, size = PIECE_BYTES): Uint8Array<ArrayBuffer>[] {
    return Array.from({ length: Math.ceil(typed.length / size) }, (_, index) =>
        typed.slice(index * size, (index + 1) * size),
    );
}

export function connectLine(options: LineOptions): Line {
    const id = randomId();
    let socket: WebSocket | null = null;
    let wasOpen = false;
    let isOver = false;
    let lostAt: number | null = null;
    let tries = 0;
    let got = 0;
    let drawn = 0;
    /** How much of that the server knows of. */
    let reported = 0;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let answer: ReturnType<typeof setTimeout> | undefined;
    /** Why it's about to end, if that's too long for what a connection is closed with. */
    let why: string | undefined;

    const send = (what: Uint8Array<ArrayBuffer> | string) => {
        if (socket?.readyState === WebSocket.OPEN) {
            socket.send(what);
        }
    };
    const tell = (what: Told) => send(JSON.stringify(what));

    function report() {
        if (drawn > reported && socket?.readyState === WebSocket.OPEN) {
            tell({ read: drawn - reported });
            reported = drawn;
        }
    }

    /** Give up on the connection if nothing comes in time. */
    function expectAnswer() {
        answer ??= setTimeout(() => {
            const silent = socket;
            socket = null;
            silent?.close(COMES_BACK);
            lose();
        }, ANSWERS_WITHIN);
    }

    function ask() {
        if (wasOpen && socket?.readyState === WebSocket.OPEN) {
            tell('asks');
            expectAnswer();
        }
    }

    function hear() {
        clearTimeout(answer);
        answer = undefined;

        if (lostAt !== null) {
            lostAt = null;
            tries = 0;
            options.onAway(false);
        }
    }

    function connect() {
        clearTimeout(retry);
        reported = drawn;

        const made = new WebSocket(options.address(wasOpen ? { id, had: { got, drawn } } : { id }));
        made.binaryType = 'arraybuffer';
        socket = made;

        if (wasOpen) {
            expectAnswer();
        }

        made.addEventListener('open', () => {
            if (made === socket) {
                options.onConnect();
                report();
                ask();
            }
        });
        made.addEventListener('message', ({ data }: MessageEvent<ArrayBuffer | string>) => {
            if (made !== socket) {
                return;
            }

            hear();

            if (typeof data !== 'string') {
                show(new Uint8Array(data));
            } else if (data !== HERE) {
                why = data;
            }
        });
        made.addEventListener('close', ({ code, reason }) => {
            if (made !== socket) {
                return;
            }

            socket = null;

            // Whatever else there is comes from the server, which knows that it's over...
            if (wasOpen && code !== 1000 && code < 4000) {
                lose();
            } else {
                end({ code, reason: why ?? reason });
            }
        });
    }

    function show(said: Uint8Array) {
        got += said.length;

        if (!wasOpen) {
            wasOpen = true;
            options.onOpen();
        }

        options.onSaid(said, () => {
            drawn += said.length;
            report();
        });
    }

    function lose() {
        clearTimeout(answer);
        answer = undefined;

        if (lostAt === null) {
            lostAt = Date.now();
            options.onAway(true);
        } else if (Date.now() - lostAt > GIVE_UP_AFTER) {
            end(LOST);

            return;
        }

        retry = setTimeout(connect, PAUSES[Math.min(tries, PAUSES.length - 1)]);
        tries += 1;
    }

    function stop() {
        isOver = true;
        clearInterval(asking);
        clearTimeout(retry);
        clearTimeout(answer);
        stopHints();
    }

    function end(event: Pick<CloseEvent, 'code' | 'reason'>) {
        stop();
        options.onEnd(event, wasOpen);
    }

    const asking = setInterval(ask, ASK_EVERY);
    const stopHints = options.hints(() => {
        if (socket) {
            ask();
        } else if (!isOver) {
            connect();
        }
    });

    connect();

    return {
        type: (typed) => {
            const pieces = lostAt === null ? piecesOf(typed) : [];

            for (const piece of pieces) {
                send(piece);

                // With an answer to each, a large paste isn't taken for a connection that nothing comes from...
                if (pieces.length > 1) {
                    tell('asks');
                }
            }
        },
        tell,
        close: () => {
            const open = socket;
            socket = null;
            stop();
            open?.close();
        },
    };
}

/** What says that the connection may have changed: a network that's back, or a page someone looks at again. */
export function connectionHints(look: () => void): () => void {
    const seen = () => {
        if (document.visibilityState === 'visible') {
            look();
        }
    };

    window.addEventListener('online', look);
    document.addEventListener('visibilitychange', seen);

    return () => {
        window.removeEventListener('online', look);
        document.removeEventListener('visibilitychange', seen);
    };
}

/** `randomUUID` isn't there on a plain http address. */
function randomId(): string {
    return Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
        byte.toString(16).padStart(2, '0'),
    ).join('');
}
