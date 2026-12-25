interface Watcher {
    onclose: (() => void) | null;
    destroy: () => void;
}

/** What Android's Back asks. It isn't in every browser, but it's where there is a Back button. */
type Watching = { CloseWatcher?: new () => Watcher };

/** Have Back on a phone do this instead, every time, until what's returned is called. */
export function watchBack(onBack: () => void): () => void {
    const Watch = (window as Watching).CloseWatcher;

    // It also takes Escape, which a page with a real keyboard sees to by itself...
    if (!Watch || !matchMedia('(pointer: coarse)').matches) {
        return () => undefined;
    }

    let watcher: Watcher;

    const watch = () => {
        watcher = new Watch();
        watcher.onclose = () => {
            // It works once, and what's on top may be a list that opened from here...
            watch();
            onBack();
        };
    };

    watch();

    return () => watcher.destroy();
}
