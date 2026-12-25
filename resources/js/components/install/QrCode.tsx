import { useEffect, useState } from 'react';

import { outlineOf } from '@/lib/qr';
import type { Outline } from '@/lib/qr';

/** A code that a phone's camera opens. The address has to be there as text too. */
export default function QrCode({ text }: { text: string }) {
    const [outline, setOutline] = useState<Outline>();

    useEffect(() => {
        let isGone = false;

        outlineOf(text)
            .then((next) => !isGone && setOutline(next))
            // Without it there's still the address...
            .catch(() => undefined);

        return () => {
            isGone = true;
        };
    }, [text]);

    // Cameras want dark on light, so it's the same in both themes...
    return (
        <svg
            role="img"
            aria-label={`QR code for ${text}`}
            viewBox={`0 0 ${outline?.size ?? 1} ${outline?.size ?? 1}`}
            shapeRendering="crispEdges"
            className="size-44 rounded-lg border"
        >
            <rect width="100%" height="100%" fill="#fff" />
            <path d={outline?.path} fill="#000" />
        </svg>
    );
}
