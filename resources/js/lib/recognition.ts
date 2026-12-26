import type { Ear, Listening } from '@/lib/recorder';
import { MAX_SECONDS } from '@/lib/speech';

/** What browsers call their own way to turn speech into text. TypeScript doesn't know it yet. */
interface Recogniser extends EventTarget {
    continuous: boolean;
    lang: string;
    start: () => void;
    stop: () => void;
    abort: () => void;
}

interface Heard extends Event {
    resultIndex: number;
    results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal: boolean }>;
}

const FAILED = 'Your browser didn’t start listening. Try again.';

const PROBLEMS: Record<string, string> = {
    aborted: 'Your browser stopped listening. Try again.',
    'audio-capture': 'No microphone was found.',
    'language-not-supported': 'This browser can’t listen in your language.',
    network: 'Your browser couldn’t reach the service it uses to listen. Try again.',
    'not-allowed':
        'The microphone is blocked for this site. Allow it in your browser, then try again.',
    'service-not-allowed': 'This browser doesn’t turn speech into text here.',
};

/** How long someone may pause in a conversation. The browser has waited a moment already by then. */
const PAUSE = 700;

/**
 * Have the browser listen. It may stop by itself in a pause, so it's started again until they're done.
 * With `onSpeaking` they're done as soon as they pause.
 */
export function recognise(events: Listening<string> & { onSpeaking?: () => void }): Ear {
    const recogniser = newRecogniser();
    const startedAt = performance.now();
    const words: string[] = [];
    let isOver = false;
    let isWanted = true;
    let problem: string | undefined;
    let pause: ReturnType<typeof setTimeout> | undefined;

    const timer = setInterval(() => {
        const seconds = (performance.now() - startedAt) / 1000;

        events.onSecond(Math.floor(seconds));

        if (seconds >= MAX_SECONDS) {
            finish();
        }
    }, 250);

    function finish() {
        isOver = true;
        recogniser.stop();
    }

    function start() {
        try {
            recogniser.start();
        } catch {
            // It may still be busy, or another tab is listening...
            problem = FAILED;
            end();
        }
    }

    function end() {
        clearInterval(timer);
        clearTimeout(pause);

        const said = words.filter(Boolean).join(' ');

        if (!isWanted) {
            return;
        }

        if (problem && !said) {
            events.onProblem(problem);
        } else {
            events.onDone(said);
        }
    }

    recogniser.continuous = true;
    recogniser.lang = navigator.language;
    recogniser.addEventListener('start', events.onStart, { once: true });
    recogniser.addEventListener('result', (event) => {
        const { results, resultIndex } = event as Heard;

        if (events.onSpeaking) {
            events.onSpeaking();
            clearTimeout(pause);
            pause = setTimeout(finish, PAUSE);
        }

        for (let index = resultIndex; index < results.length; index++) {
            const result = results[index];

            if (result?.isFinal) {
                words.push(result[0]?.transcript.trim() ?? '');
            }
        }
    });
    recogniser.addEventListener('error', (event) => {
        problem = PROBLEMS[(event as Event & { error: string }).error];
        isOver ||= problem !== undefined;
    });
    recogniser.addEventListener('end', () => (isOver ? end() : start()));
    start();

    return {
        finish,
        cancel: () => {
            isOver = true;
            isWanted = false;
            recogniser.abort();
        },
    };
}

interface SpeechWindow extends Window {
    SpeechRecognition?: new () => Recogniser;
    webkitSpeechRecognition?: new () => Recogniser;
}

function newRecogniser(): Recogniser {
    const { SpeechRecognition, webkitSpeechRecognition } = window as SpeechWindow;
    const Kind = SpeechRecognition ?? webkitSpeechRecognition;

    if (!Kind) {
        throw new Error('this browser has no speech recognition');
    }

    return new Kind();
}
