type Job = () => void;

const waiting = new Set<Job>();
let isWorking = false;

/**
 * Do something that can wait, once the browser has nothing better to do. All of it is done one by
 * one, with room in between, so that a page with much to do still scrolls and types. Returns a way
 * to call it off.
 */
export function whenIdle(job: Job): () => void {
    waiting.add(job);

    if (!isWorking) {
        isWorking = true;
        rest();
    }

    return () => waiting.delete(job);
}

function rest(): void {
    // Safari doesn't have it...
    if ('requestIdleCallback' in globalThis) {
        requestIdleCallback(doNext, { timeout: 200 });
    } else {
        setTimeout(doNext, 10);
    }
}

function doNext(): void {
    const [job] = waiting;

    if (!job) {
        isWorking = false;

        return;
    }

    waiting.delete(job);
    rest();
    job();
}
