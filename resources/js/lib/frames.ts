import { keep, kept } from '@/lib/kept';

/** The empty frame that shows HTML. The server says there what it may do, so it never comes from elsewhere. */
export const FRAME = '/p/frame';

/**
 * What the frame may do besides. Never `allow-same-origin`, or a nano's script could do anything here that the
 * person looking at it can.
 */
export const SANDBOX = 'allow-scripts allow-forms allow-modals';

const RUNNING = 'running-html';

/**
 * What ran when this tab was last here, if it never got to say that it stopped. Then it may have frozen the
 * tab, and would do that again.
 */
let suspect = kept('sessionStorage', RUNNING) || null;

export function mayHaveFrozen(id: string): boolean {
    return suspect === id;
}

/** Remember that something runs, for as long as someone can see it. Phones end tabs in the background by themselves. */
export function whileRunning(id: string): () => void {
    const say = () =>
        keep('sessionStorage', RUNNING, document.visibilityState === 'visible' ? id : '');
    const forget = () => keep('sessionStorage', RUNNING, '');

    suspect = null;
    say();
    document.addEventListener('visibilitychange', say);
    window.addEventListener('pageshow', say);
    window.addEventListener('pagehide', forget);

    return () => {
        document.removeEventListener('visibilitychange', say);
        window.removeEventListener('pageshow', say);
        window.removeEventListener('pagehide', forget);
        forget();
    };
}

/** What a frame has to say. It's a stranger's word, whatever it is. */
export type FromFrame = { kind: 'ready' } | { kind: 'link'; address: string };

export function readFrame(data: unknown, here: string): FromFrame | undefined {
    if (typeof data !== 'object' || data === null) {
        return undefined;
    }

    if ('ready' in data) {
        return { kind: 'ready' };
    }

    const link = 'link' in data && typeof data.link === 'string' ? data.link : '';

    if (link.length > 2000 || !URL.canParse(link)) {
        return undefined;
    }

    const { protocol, origin, href } = new URL(link);

    // A link to a file beside it leads nowhere, because there's only the one...
    return ['https:', 'http:', 'mailto:'].includes(protocol) && origin !== here
        ? { kind: 'link', address: href }
        : undefined;
}

/** Print what's in the frame, if there is one, and not the little of it that fits on the screen. */
export function printArtifact(): void {
    const frame = document.querySelector<HTMLIFrameElement>('iframe[data-artifact]');

    if (frame) {
        frame.contentWindow?.postMessage({ print: true }, '*');
    } else {
        window.print();
    }
}
