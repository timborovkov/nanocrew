import { loudness, MAX_SECONDS, recordingFormat } from '@/lib/speech';
import { followTurns } from '@/lib/turns';

/** What someone said, kept in this tab until it's written down. */
export interface Recording {
    sound: Blob;
    seconds: number;
    /** How loud it got, if the browser could tell. */
    loudest?: number;
}

/** What happens while someone speaks. */
export interface Listening<Result> {
    onStart: () => void;
    onLevel: (level: number) => void;
    onSecond: (seconds: number) => void;
    onProblem: (problem: string) => void;
    /** Once it's over, and only if nobody gave up. */
    onDone: (result: Result) => void;
}

/** A way to stop listening: with what was said so far, or without it. */
export interface Ear {
    finish: () => void;
    cancel: () => void;
}

const BLOCKED =
    'The microphone is blocked for this site. Allow it in your browser, then try again.';
const FAILED = 'The microphone didn’t start. Try again.';

/** Speech stays clear at this rate, and ten minutes stay well under the server's limit. */
const BITS_PER_SECOND = 48_000;
const LOOK_EVERY = 100;
/** How long a browser may take to say how loud it is, and how much of an empty room is kept. */
const DEAF_AFTER = 4000;
const FORGET_AFTER = 8000;

/** An open microphone. Nothing is recorded or sent by itself. */
export interface Microphone {
    stream: MediaStream;
    /** How loud it is right now. Some browsers don't let a page know until later, or at all. */
    level: () => number | undefined;
    /** Hear nothing for a while, without asking for permission again. */
    mute: (isMuted: boolean) => void;
    close: () => void;
}

/** Record until it's finished, or for as long as is allowed. Nothing leaves the browser here. */
export async function record(events: Listening<Recording>): Promise<Ear | undefined> {
    const microphone = await openMicrophone(events.onProblem);

    if (!microphone) {
        return undefined;
    }

    try {
        return recordFrom(microphone, events, microphone.close);
    } catch {
        microphone.close();
        events.onProblem(FAILED);

        return undefined;
    }
}

/** Ask for the microphone. `onGone` is called if something takes it away later, such as a phone call. */
export async function openMicrophone(
    onProblem: (problem: string) => void,
    onGone?: () => void,
): Promise<Microphone | undefined> {
    let stream: MediaStream | undefined;

    try {
        stream = await navigator.mediaDevices.getUserMedia({
            audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        });

        const tracks = stream.getTracks();
        const meter = measure(stream);

        if (onGone) {
            tracks.forEach((track) => track.addEventListener('ended', onGone));
        }

        return {
            stream,
            level: meter.level,
            mute: (isMuted) =>
                tracks.forEach((track) => {
                    track.enabled = !isMuted;
                }),
            close: () => {
                meter.close();
                tracks.forEach((track) => track.stop());
            },
        };
    } catch (error) {
        stream?.getTracks().forEach((track) => track.stop());
        onProblem(whyNoMicrophone(error));

        return undefined;
    }
}

/** What happens while someone takes their turn in a conversation. */
export interface Turn extends Omit<Listening<Recording>, 'onSecond' | 'onStart' | 'onProblem'> {
    /** They've begun to speak. */
    onSpeaking: () => void;
    /** The browser doesn't say how loud it is, so nobody can tell when they're done. */
    onDeaf: () => void;
}

/** Record until someone has spoken and stopped. What comes before is thrown away now and then. */
export function recordTurn(microphone: Microphone, events: Turn): Ear {
    const turns = followTurns();
    const startedAt = performance.now();
    let isOver = false;
    let hears = false;
    let ear = begin();

    function begin(): Ear {
        const beganAt = performance.now();

        return recordFrom(microphone, {
            onStart: () => undefined,
            onProblem: () => undefined,
            onLevel: (level) => {
                const step = turns.hear(level, performance.now());

                hears = true;
                events.onLevel(level);

                if (step === 'begins') {
                    events.onSpeaking();
                } else if (step === 'over') {
                    isOver = true;
                    ear.finish();
                }
            },
            onSecond: () => {
                const now = performance.now();

                if (isOver) {
                    return;
                }

                if (!hears && now - startedAt > DEAF_AFTER) {
                    isOver = true;
                    ear.cancel();
                    events.onDeaf();
                } else if (!turns.isSpeaking() && now - beganAt > FORGET_AFTER) {
                    // Or the sound of an empty room gets longer and longer...
                    ear.cancel();
                    ear = begin();
                }
            },
            onDone: events.onDone,
        });
    }

    return { finish: () => ear.finish(), cancel: () => ear.cancel() };
}

function recordFrom(
    { stream, level: measured }: Microphone,
    events: Listening<Recording>,
    onStop?: () => void,
): Ear {
    const recorder = new MediaRecorder(stream, {
        mimeType: recordingFormat((format) => MediaRecorder.isTypeSupported(format)),
        audioBitsPerSecond: BITS_PER_SECOND,
    });
    const parts: Blob[] = [];
    let startedAt = performance.now();
    let isWanted = true;
    let loudest: number | undefined;

    const seconds = () => (performance.now() - startedAt) / 1000;
    const stop = () => {
        if (recorder.state !== 'inactive') {
            recorder.stop();
        }
    };

    const timer = setInterval(() => {
        const level = measured();

        if (level !== undefined) {
            loudest = Math.max(loudest ?? 0, level);
            events.onLevel(level);
        }

        events.onSecond(Math.floor(seconds()));

        if (seconds() >= MAX_SECONDS) {
            stop();
        }
    }, LOOK_EVERY);

    recorder.addEventListener('start', () => {
        startedAt = performance.now();
        events.onStart();
    });
    recorder.addEventListener('dataavailable', ({ data }) => parts.push(data));
    // Also when the microphone is unplugged or a call takes it, which keeps what was said until then...
    recorder.addEventListener('stop', () => {
        const length = seconds();

        clearInterval(timer);
        onStop?.();

        if (isWanted) {
            events.onDone({
                sound: new Blob(parts, { type: recorder.mimeType }),
                seconds: length,
                loudest,
            });
        }
    });
    recorder.start();

    return {
        finish: stop,
        cancel: () => {
            isWanted = false;
            stop();
        },
    };
}

/** Listen along to how loud it is. */
function measure(stream: MediaStream): { level: () => number | undefined; close: () => void } {
    const context = new AudioContext();
    const analyser = context.createAnalyser();
    const samples = new Float32Array(analyser.fftSize);

    context.createMediaStreamSource(stream).connect(analyser);
    void context.resume();

    return {
        level: () => {
            if (context.state !== 'running') {
                return undefined;
            }

            analyser.getFloatTimeDomainData(samples);

            return loudness(samples);
        },
        close: () => void context.close(),
    };
}

export function whyNoMicrophone(error: unknown): string {
    const name = error instanceof DOMException ? error.name : '';

    return (
        {
            NotAllowedError: BLOCKED,
            NotFoundError: 'No microphone was found.',
            NotReadableError: 'Another app is using the microphone.',
        }[name] ?? FAILED
    );
}
