import { useLayoutEffect, useRef } from 'react';

import { DialogBack } from '@/components/BackCloses';
import { pressEscape } from '@/lib/escape';
import { usePhone } from '@/lib/media';
import { closesSheet } from '@/lib/screens';
import { followSwipe } from '@/lib/swipe';

/** A menu's place comes with the element itself, so only what's important wins. */
export const SHEET_PLACE =
    'max-md:fixed! max-md:inset-x-0! max-md:top-auto! max-md:bottom-0! max-md:w-full! max-md:transform-none!';

export const SHEET_LOOK =
    'sheet max-md:max-h-[calc(var(--visible)*0.8)] max-md:w-full! max-md:max-w-none! max-md:overscroll-contain max-md:rounded-t-4xl max-md:rounded-b-none max-md:p-2 max-md:pb-[calc(0.5rem+var(--safe-bottom))] max-md:shadow-none max-md:ring-0';

export const SHEET_SCRIM = 'sheet-scrim fixed inset-0 z-50 bg-overlay md:hidden';

/**
 * At the top of a menu, which is a sheet from the bottom of a phone. A finger pulls that away, from
 * anywhere on it unless it scrolls, and from here in any case.
 */
export function SheetGrip() {
    const grip = useRef<HTMLDivElement>(null);
    const isPhone = usePhone();

    useLayoutEffect(() => {
        const sheet = grip.current?.closest<HTMLElement>('.sheet');

        if (!isPhone || !sheet) {
            return undefined;
        }

        const scrolls = sheet.scrollHeight > sheet.clientHeight;
        const held = scrolls ? grip.current : sheet;
        const pull = (event: PointerEvent) => pullAway(sheet, event);

        held?.style.setProperty('touch-action', 'none');
        held?.addEventListener('pointerdown', pull);

        return () => {
            held?.style.removeProperty('touch-action');
            held?.removeEventListener('pointerdown', pull);
        };
    }, [isPhone]);

    return (
        <>
            <DialogBack />
            <div ref={grip} aria-hidden="true" className="grid h-6 place-items-center md:hidden">
                <span className="h-1 w-9 rounded-full bg-input" />
            </div>
        </>
    );
}

function pullAway(sheet: HTMLElement, event: PointerEvent): void {
    if (event.pointerType !== 'touch' || !event.isPrimary) {
        return;
    }

    const letGo = () => {
        delete sheet.dataset.held;
        sheet.style.translate = '';
    };

    followSwipe(
        event,
        { toward: 'down' },
        {
            onStart: () => {
                sheet.dataset.held = '';
            },
            onMove: (pulled) => {
                sheet.style.translate = `0 ${pulled}px`;
            },
            onEnd: (pulled, speed) => {
                if (closesSheet(pulled, speed)) {
                    // It goes on from where it is...
                    pressEscape();
                } else {
                    letGo();
                }
            },
            onCancel: letGo,
        },
    );
}
