import { useEffect, useState } from 'react';
import type { ComponentType } from 'react';

/**
 * A part of a page whose code loads after the page, with `load` or once it's needed. When the code is there,
 * which it nearly always is by then, it's drawn with what's around it.
 */
export function later<Props extends object>(
    read: () => Promise<{ default: ComponentType<Props> }>,
) {
    let code: ComponentType<Props> | undefined;

    const load = async () => {
        code ??= (await read()).default;

        return code;
    };

    function Later(props: Props) {
        const [Part, setPart] = useState(() => code);

        useEffect(() => {
            if (Part) {
                return undefined;
            }

            let isGone = false;

            load().then(
                (part) => isGone || setPart(() => part),
                // `watchVersion` hears of it, and asks whether the app is a new one...
                () => undefined,
            );

            return () => {
                isGone = true;
            };
        }, [Part]);

        return Part && <Part {...props} />;
    }

    return Object.assign(Later, { load });
}
