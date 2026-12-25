/** An element that plays sound, for tests. The app only ever makes one, so this is it. */
export const element = {
    src: '',
    isPaused: true,
    get paused() {
        return this.isPaused;
    },
    /** What `play` throws, if it does. */
    refusal: undefined as string | undefined,
    onplaying: null as (() => void) | null,
    onended: null as (() => void) | null,
    onerror: null as (() => void) | null,
    play() {
        if (this.refusal) {
            return Promise.reject(new DOMException('refused', this.refusal));
        }

        this.isPaused = false;
        queueMicrotask(() => this.onplaying?.());

        return Promise.resolve();
    },
    pause() {
        this.isPaused = true;
    },
    removeAttribute() {
        this.src = '';
    },
    load: () => undefined,
};

class Words {
    voice: SpeechSynthesisVoice | null = null;
    lang = '';
    onstart: (() => void) | null = null;
    onend: (() => void) | null = null;
    onerror: ((event: { error: string }) => void) | null = null;

    constructor(readonly text: string) {}
}

export function deviceVoice(name: string, lang: string, more: Partial<SpeechSynthesisVoice> = {}) {
    return { name, lang, localService: true, default: false, voiceURI: name, ...more };
}

/** A browser that can be heard. `remove` puts the old one back. */
export function fakePlayer(voices = [deviceVoice('Anna', 'en-GB')]) {
    const spoken: Words[] = [];
    const speechSynthesis = Object.assign(new EventTarget(), {
        getVoices: () => voices,
        speak: (words: Words) => {
            // The empty one only asks for permission...
            if (words.text) {
                spoken.push(words);
                queueMicrotask(() => words.onstart?.());
            }
        },
        cancel: () => spoken.at(-1)?.onerror?.({ error: 'canceled' }),
    });
    const globals = {
        window: Object.assign(new EventTarget(), { speechSynthesis }),
        navigator: { language: 'en-GB' },
        speechSynthesis,
        SpeechSynthesisUtterance: Words,
        Audio: function Audio() {
            return element;
        },
    };
    const before = Object.keys(globals).map(
        (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const,
    );

    for (const [name, value] of Object.entries(globals)) {
        Object.defineProperty(globalThis, name, { configurable: true, writable: true, value });
    }

    return {
        spoken,
        remove: () => {
            for (const [name, old] of before) {
                if (old) {
                    Object.defineProperty(globalThis, name, old);
                } else {
                    Reflect.deleteProperty(globalThis, name);
                }
            }
        },
    };
}
