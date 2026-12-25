import { loudness, MAX_SECONDS, recordingFormat } from '@/lib/speech';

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

/** Record until it's finished, or for as long as is allowed. Nothing leaves the browser here. */
export async function record(events: Listening<Recording>): Promise<Ear | undefined> {
    let stream: MediaStream;

    try {
        stream = await navigator.mediaDevices.getUserMedia({
            audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        });
    } catch (error) {
        events.onProblem(whyNoMicrophone(error));

        return undefined;
    }

    try {
        return recordFrom(stream, events);
    } catch {
        stream.getTracks().forEach((track) => track.stop());
        events.onProblem(FAILED);

        return undefined;
    }
}

function recordFrom(stream: MediaStream, events: Listening<Recording>): Ear {
    const recorder = new MediaRecorder(stream, {
        mimeType: recordingFormat((format) => MediaRecorder.isTypeSupported(format)),
        audioBitsPerSecond: BITS_PER_SECOND,
    });
    const meter = measure(stream);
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
        const level = meter.level();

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
        meter.close();
        stream.getTracks().forEach((track) => track.stop());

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

/** Listen along to how loud it is. Some browsers don't let a page do that until later, or at all. */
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
