/** How much longer the page is left alone than the last time took. */
const REST = 2;
/** So what's written still keeps coming where drawing it takes long, or a page was held up once. */
const LONGEST_REST = 250;

/**
 * Run something with the next frame, once for all that asked until then. A page in the background gets no
 * frames, so there it runs at once.
 *
 * Where running it and drawing what changed takes long, it runs less often. Otherwise nothing would be
 * left for what someone types meanwhile.
 */
export function oncePerFrame(run: () => void): () => void {
    let isWaiting = false;
    let restsUntil = 0;

    const finish = () => {
        if (!isWaiting) {
            return;
        }

        const start = performance.now();
        isWaiting = false;
        run();

        // Once the frame is drawn, which often takes longer than the work before it...
        setTimeout(() => {
            const end = performance.now();
            restsUntil = end + Math.min((end - start) * REST, LONGEST_REST);
        });
    };

    const nextFrame = () => requestAnimationFrame(finish);

    return () => {
        const wasWaiting = isWaiting;
        isWaiting = true;

        if (document.hidden) {
            finish();
        } else if (!wasWaiting) {
            const rest = restsUntil - performance.now();

            if (rest > 0) {
                setTimeout(nextFrame, rest);
            } else {
                nextFrame();
            }
        }
    };
}
