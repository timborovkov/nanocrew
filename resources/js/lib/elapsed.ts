import { useEffect, useState } from 'react';

/** Counts on from what the server said, without asking what time it is there. */
export function useElapsed(milliseconds: number, isRunning: boolean): number {
    const [counted, setCounted] = useState({ from: milliseconds, passed: 0 });

    useEffect(() => {
        if (!isRunning) {
            return undefined;
        }

        const since = performance.now();
        const timer = setInterval(
            () => setCounted({ from: milliseconds, passed: performance.now() - since }),
            1000,
        );

        return () => clearInterval(timer);
    }, [milliseconds, isRunning]);

    return milliseconds + (isRunning && counted.from === milliseconds ? counted.passed : 0);
}
