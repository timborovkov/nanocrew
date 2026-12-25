/** What the server and this page send each other: 16 bits, 24,000 times a second. */
const RATE = 24_000;
/** Sound that comes in a little late still follows without a gap. */
const HEAD_START = 0.08;

/** Plays what a nano says, piece by piece as it comes in. */
export interface Speaker {
    /** The sound from now on belongs to this. */
    begin: (item: string) => void;
    add: (sound: ArrayBuffer) => void;
    /** Be silent at once. Returns what was cut off, and how many milliseconds of it were heard. */
    hush: () => Heard[];
    /** How many milliseconds are still to be heard. */
    remaining: () => number;
    close: () => void;
}

export interface Heard {
    item: string;
    ms: number;
}

interface Piece {
    item: string;
    source: AudioBufferSourceNode;
    startsAt: number;
    seconds: number;
}

/** Call it in a tap, or a phone stays silent. `onChange` says whether something can be heard. */
export function openSpeaker(onChange: (isPlaying: boolean) => void): Speaker {
    const context = new AudioContext({ sampleRate: RATE });
    let pieces: Piece[] = [];
    let played: Record<string, number> = {};
    let item: string | undefined;
    let endsAt = 0;

    void context.resume();

    function finish(piece: Piece) {
        pieces = pieces.filter((other) => other !== piece);
        played[piece.item] = (played[piece.item] ?? 0) + piece.seconds;

        if (pieces.length === 0) {
            onChange(false);
        }
    }

    return {
        begin: (next) => {
            item = next;
        },
        add: (sound) => {
            const samples = readSound(sound);

            // The rest of what was cut off may still come in...
            if (item === undefined || samples.length === 0) {
                return;
            }

            const buffer = context.createBuffer(1, samples.length, RATE);
            const source = context.createBufferSource();

            buffer.copyToChannel(samples, 0);
            source.buffer = buffer;
            source.connect(context.destination);

            const isFirst = pieces.length === 0;
            const startsAt = Math.max(endsAt, context.currentTime + (isFirst ? HEAD_START : 0));
            const piece = { item, source, startsAt, seconds: samples.length / RATE };

            endsAt = startsAt + piece.seconds;
            pieces.push(piece);
            source.addEventListener('ended', () => pieces.includes(piece) && finish(piece));
            source.start(startsAt);

            if (isFirst) {
                onChange(true);
            }
        },
        hush: () => {
            const cut = pieces;
            const heard = howMuchWasHeard(cut, played, context.currentTime);

            pieces = [];
            played = {};
            item = undefined;
            endsAt = 0;
            cut.forEach(({ source }) => source.stop());

            if (cut.length > 0) {
                onChange(false);
            }

            return heard;
        },
        remaining: () => (pieces.length > 0 ? Math.max(0, endsAt - context.currentTime) * 1000 : 0),
        close: () => void context.close(),
    };
}

/** For each thing that was cut off, what was played of it before `now`. */
export function howMuchWasHeard(
    cut: Pick<Piece, 'item' | 'startsAt' | 'seconds'>[],
    played: Record<string, number>,
    now: number,
): Heard[] {
    return [...new Set(cut.map(({ item }) => item))].map((item) => {
        const seconds = cut
            .filter((piece) => piece.item === item)
            .map((piece) => Math.min(piece.seconds, Math.max(0, now - piece.startsAt)))
            .reduce((sum, part) => sum + part, played[item] ?? 0);

        return { item, ms: Math.floor(seconds * 1000) };
    });
}

/** Turn what came in into what a browser plays. */
export function readSound(sound: ArrayBuffer): Float32Array<ArrayBuffer> {
    const view = new DataView(sound);

    // Half a sample would make noise of all that follows...
    return Float32Array.from(
        { length: Math.floor(sound.byteLength / 2) },
        (_, index) => view.getInt16(index * 2, true) / 32_768,
    );
}

/** Pass on what the microphone hears, also its silence. Returns how to stop. */
export async function capture(
    stream: MediaStream,
    onSound: (sound: ArrayBuffer) => void,
): Promise<() => void> {
    const context = new AudioContext();

    try {
        await context.audioWorklet.addModule(
            new URL('./microphone.worklet.js?no-inline', import.meta.url).href,
        );

        const node = new AudioWorkletNode(context, 'microphone', { numberOfOutputs: 0 });

        node.port.addEventListener('message', ({ data }: MessageEvent<ArrayBuffer>) =>
            onSound(data),
        );
        node.port.start();
        context.createMediaStreamSource(stream).connect(node);
        void context.resume();
    } catch (error) {
        void context.close();

        throw error;
    }

    return () => void context.close();
}
