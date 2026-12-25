/**
 * Run something with the next frame, once for all that asked until then. A page in the background gets no
 * frames, so there it runs at once.
 */
export function oncePerFrame(run: () => void): () => void {
    let isWaiting = false;

    const finish = () => {
        if (isWaiting) {
            isWaiting = false;
            run();
        }
    };

    return () => {
        const wasWaiting = isWaiting;
        isWaiting = true;

        if (document.hidden) {
            finish();
        } else if (!wasWaiting) {
            requestAnimationFrame(finish);
        }
    };
}
