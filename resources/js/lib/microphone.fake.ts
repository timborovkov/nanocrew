/** A browser with a microphone, for tests. Nothing here listens to anything. */
export interface FakeMicrophone {
    /** The recordings that were started, the latest last. */
    recorders: FakeRecorder[];
    /** The times the browser itself listened, the latest last. */
    recognisers: FakeRecogniser[];
    /** Whether something still uses the microphone. */
    isListening: () => boolean;
    /** What `getUserMedia` does, unless it just says yes. */
    microphone: { answer?: () => Promise<void> };
    /** How long anything said takes, in seconds. */
    speech: { seconds: number };
    /** How loud it is. */
    room: { level: number };
    /** Let time go by, in milliseconds. */
    pass: (time: number) => void;
    /** Whether closing the tab would be held up. */
    holdsTab: () => boolean;
    remove: () => void;
}

class FakeRecorder extends EventTarget {
    static isTypeSupported = () => true;
    state = 'inactive';
    mimeType = 'audio/webm';

    start() {
        this.state = 'recording';
        queueMicrotask(() => this.dispatchEvent(new Event('start')));
    }

    stop() {
        this.state = 'inactive';
        queueMicrotask(() => {
            this.dispatchEvent(
                Object.assign(new Event('dataavailable'), { data: new Blob(['sound']) }),
            );
            this.dispatchEvent(new Event('stop'));
        });
    }
}

class FakeRecogniser extends EventTarget {
    /** What `start` throws, if it does. */
    static refuses = false;
    continuous = false;
    lang = '';
    runs = 0;
    aborted = false;

    start() {
        if (FakeRecogniser.refuses) {
            throw new DOMException('already started', 'InvalidStateError');
        }

        this.runs += 1;
        queueMicrotask(() => this.dispatchEvent(new Event('start')));
    }

    stop() {
        queueMicrotask(() => this.dispatchEvent(new Event('end')));
    }

    abort() {
        this.aborted = true;
        this.fail('aborted');
    }

    hear(words: string) {
        const result = Object.assign([{ transcript: words }], { isFinal: true });

        this.dispatchEvent(
            Object.assign(new Event('result'), { resultIndex: 0, results: [result] }),
        );
    }

    fail(error: string) {
        this.dispatchEvent(Object.assign(new Event('error'), { error }));
        this.dispatchEvent(new Event('end'));
    }
}

export function refuseToRecognise(refuses: boolean): void {
    FakeRecogniser.refuses = refuses;
}

/** Put it in place of the globals. `remove` puts them back. */
export function fakeMicrophone(): FakeMicrophone {
    const recorders: FakeRecorder[] = [];
    const recognisers: FakeRecogniser[] = [];
    const tracks = new Set<object>();
    const microphone: FakeMicrophone['microphone'] = {};
    const speech = { seconds: 2 };
    const room = { level: 0.2 };
    let now = 0;
    const kept = new Map<string, string>();
    const window = new EventTarget();
    const analyser = {
        fftSize: 4,
        getFloatTimeDomainData: (samples: Float32Array) => samples.fill(room.level),
    };

    const globals = {
        window: Object.assign(window, {
            isSecureContext: true,
            MediaRecorder: FakeRecorder,
            webkitSpeechRecognition: class extends FakeRecogniser {
                constructor() {
                    super();
                    recognisers.push(this);
                }
            },
        }),
        navigator: {
            language: 'en',
            userAgent: 'Chrome',
            maxTouchPoints: 0,
            mediaDevices: {
                getUserMedia: async () => {
                    await microphone.answer?.();

                    const track = Object.assign(new EventTarget(), {
                        enabled: true,
                        stop: () => void tracks.delete(track),
                    });
                    tracks.add(track);

                    return { getTracks: () => [track] };
                },
            },
        },
        MediaRecorder: class extends FakeRecorder {
            constructor() {
                super();
                recorders.push(this);
            }

            stop() {
                now += speech.seconds * 1000;
                super.stop();
            }
        },
        performance: { now: () => now, getEntriesByType: () => [] },
        AudioContext: class {
            state = 'running';
            createAnalyser = () => analyser;
            createMediaStreamSource = () => ({ connect: () => undefined });
            resume = () => Promise.resolve();
            close = () => Promise.resolve();
        },
        localStorage: {
            getItem: (name: string) => kept.get(name) ?? null,
            setItem: (name: string, value: string) => kept.set(name, value),
        },
    };
    const before = Object.keys(globals).map(
        (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const,
    );

    for (const [name, value] of Object.entries(globals)) {
        Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
    }

    return {
        recorders,
        recognisers,
        microphone,
        speech,
        room,
        pass: (time) => {
            now += time;
        },
        isListening: () => tracks.size > 0,
        holdsTab: () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true })),
        remove: () => {
            FakeRecogniser.refuses = false;

            for (const [name, descriptor] of before) {
                if (descriptor) {
                    Object.defineProperty(globalThis, name, descriptor);
                } else {
                    Reflect.deleteProperty(globalThis, name);
                }
            }
        },
    };
}
