import { afterEach, expect, mock, test } from 'bun:test';

import { watchBack } from '@/lib/back';
import { fakeBrowser } from '@/lib/browser.fake';

let browser: ReturnType<typeof fakeBrowser>;

afterEach(() => browser.close());

class Watcher {
    static readonly all: Watcher[] = [];
    onclose: (() => void) | null = null;
    destroy = mock();

    constructor() {
        Watcher.all.push(this);
    }
}

function start(media: string[]) {
    browser = fakeBrowser({ media });
    Watcher.all.length = 0;
    Object.assign(browser.window, { CloseWatcher: Watcher });
}

test('Back works every time, until what it closes is gone', () => {
    start(['coarse']);
    const back = mock();
    const stop = watchBack(back);

    Watcher.all.at(-1)?.onclose?.();
    Watcher.all.at(-1)?.onclose?.();
    expect(back).toHaveBeenCalledTimes(2);
    expect(Watcher.all).toHaveLength(3);

    stop();
    expect(Watcher.all.at(-1)?.destroy).toHaveBeenCalledTimes(1);
});

test('Escape stays with the page where there is a real keyboard', () => {
    start([]);
    watchBack(mock())();

    expect(Watcher.all).toEqual([]);
});
