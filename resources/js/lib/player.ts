/** How something that was playing came to its end. */
export type End = 'ended' | 'failed' | 'blocked';

/** One piece of what's read. Nothing more is heard of it once it's stopped. */
export interface Track {
    pause: () => void;
    resume: () => void;
    stop: () => void;
}

export interface Events {
    /** It can be heard now. */
    onStart: () => void;
    onEnd: (end: End) => void;
}

/** A moment of nothing, as a sound file. */
const SILENCE = `data:audio/wav;base64,UklGRsQAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YaAAAA${'A'.repeat(214)}`;
/** How long a browser may take to say which voices it has. */
const LOOKING = 1000;

/** The same one each time, because a phone only lets an element play later if a tap made it play before. */
let audio: HTMLAudioElement | undefined;
let isUnlocked = false;

/** Call this in a tap, before anything that takes time. Without it a phone stays silent afterwards. */
export function unlock(): void {
    // What's playing would be cut off, and shows that it can...
    if (isUnlocked || (audio && !audio.paused)) {
        return;
    }

    isUnlocked = true;
    audio ??= new Audio();
    audio.src = SILENCE;
    audio.play().catch((error: unknown) => {
        isUnlocked = !isRefused(error);
    });

    if ('speechSynthesis' in window) {
        speechSynthesis.speak(new SpeechSynthesisUtterance(''));
    }
}

/** Play the sound at this address. */
export function playSound(url: string, { onStart, onEnd }: Events): Track {
    const element = (audio ??= new Audio());
    let isOver = false;

    function stop() {
        if (isOver) {
            return;
        }

        isOver = true;
        element.onplaying = null;
        element.onended = null;
        element.onerror = null;
        element.pause();
        element.removeAttribute('src');
        // Or it goes on loading the rest...
        element.load();
    }

    function finish(end: End) {
        if (!isOver) {
            stop();
            onEnd(end);
        }
    }

    function play() {
        element.play().catch((error: unknown) => {
            // Pausing it before it began is no problem...
            if (!(error instanceof DOMException && error.name === 'AbortError')) {
                finish(isRefused(error) ? 'blocked' : 'failed');
            }
        });
    }

    element.onplaying = () => {
        isUnlocked = true;
        onStart();
    };
    element.onended = () => finish('ended');
    element.onerror = () => finish('failed');
    element.src = url;
    play();

    return { pause: () => element.pause(), resume: play, stop };
}

/** Have the device read this itself. */
export function playWords(
    text: string,
    voice: SpeechSynthesisVoice,
    { onStart, onEnd }: Events,
): Track {
    let current: SpeechSynthesisUtterance | undefined;

    function speak() {
        const words = new SpeechSynthesisUtterance(text);
        const isCurrent = () => current === words;

        words.voice = voice;
        words.lang = voice.lang;
        words.onstart = () => isCurrent() && onStart();
        words.onend = () => isCurrent() && onEnd('ended');
        words.onerror = ({ error }) =>
            isCurrent() && onEnd(error === 'not-allowed' ? 'blocked' : 'failed');
        current = words;
        speechSynthesis.speak(words);
    }

    function stop() {
        current = undefined;
        speechSynthesis.cancel();
    }

    speak();

    // Not every phone can pause, so it reads this piece again...
    return { pause: stop, resume: speak, stop };
}

/** The voices this device has itself. The others send the text to the browser's maker. */
export async function deviceVoices(): Promise<SpeechSynthesisVoice[]> {
    if (!('speechSynthesis' in window)) {
        return [];
    }

    if (speechSynthesis.getVoices().length === 0) {
        await new Promise<void>((resolve) => {
            speechSynthesis.addEventListener('voiceschanged', () => resolve(), { once: true });
            setTimeout(resolve, LOOKING);
        });
    }

    return speechSynthesis.getVoices().filter(({ localService }) => localService);
}

/** The one they picked if it's here, or the best for their language. */
export function chooseVoice(
    voices: SpeechSynthesisVoice[],
    name: string | null,
    language: string,
): SpeechSynthesisVoice | undefined {
    const [main = language] = language.split('-');
    const speaks = (wanted: string) =>
        voices.filter(({ lang }) => lang.replace('_', '-').startsWith(wanted));
    const theirs = [...speaks(language), ...speaks(main)];

    return (
        voices.find((voice) => voice.name === name) ??
        theirs.find((voice) => voice.default) ??
        theirs[0] ??
        voices.find((voice) => voice.default) ??
        voices[0]
    );
}

function isRefused(error: unknown): boolean {
    return error instanceof DOMException && error.name === 'NotAllowedError';
}
