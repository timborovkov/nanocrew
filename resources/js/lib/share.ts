import { changeDraft } from '@/lib/drafts';
import { choose, pick, shrink } from '@/lib/files';

/** What a phone shared with the app. */
export interface Shared {
    text: string;
    files: File[];
}

/** Take it from the browser's worker, which then forgets it. */
export function takeShared(): Promise<Shared | undefined> {
    const worker = navigator.serviceWorker?.controller;

    if (!worker) {
        return Promise.resolve(undefined);
    }

    return new Promise((resolve) => {
        const { port1, port2 } = new MessageChannel();

        port1.addEventListener('message', ({ data }: MessageEvent<Shared | undefined>) => {
            resolve(data);
            port1.close();
        });
        port1.start();
        worker.postMessage('take-shared', [port2]);
    });
}

/** Put it in a chat's message, after what's there. Only someone who presses Send sends it. */
export async function fill(chat: string, { text, files }: Shared): Promise<void> {
    const smaller = await Promise.all(files.map(shrink));

    changeDraft(chat, (draft) => {
        const chosen = choose(smaller, draft.picks.length);

        return {
            text: [draft.text, text].filter(Boolean).join('\n'),
            picks: [...draft.picks, ...chosen.files.map(pick)],
            problem: chosen.problem,
        };
    });
}
