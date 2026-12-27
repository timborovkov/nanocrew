import { expect, mock, test } from 'bun:test';

import { Children, isValidElement } from 'react';
import type { ReactElement, ReactNode } from 'react';

import BackCloses, { DialogBack } from '@/components/BackCloses';
import { ControlDialog } from '@/components/computer/TakeControl';
import { DialogContent } from '@/components/ui/dialog';

type Props = Record<string, unknown> & { children?: ReactNode };

/** The first element of this kind in what a component gives. */
function find(node: ReactNode, kind: unknown): ReactElement<Props> | undefined {
    for (const child of Children.toArray(node)) {
        if (isValidElement<Props>(child)) {
            const found = child.type === kind ? child : find(child.props.children, kind);

            if (found) {
                return found;
            }
        }
    }

    return undefined;
}

test('Back hands control back, and Escape is left to the screen', () => {
    const change = mock();
    const dialog = ControlDialog({ open: true, onChange: change, trigger: null, children: null });
    const content = find(dialog, DialogContent);
    const back = find(DialogContent({ ...content?.props }), DialogBack);
    const onBack = back?.props.onBack as () => void;
    const closes = find(DialogBack({ onBack }), BackCloses);

    (closes?.props.onBack as () => void)();
    expect(change.mock.calls).toEqual([[false]]);

    (dialog.props as { onOpenChange: (open: boolean, why: object) => void }).onOpenChange(false, {
        reason: 'escape-key',
    });
    expect(change).toHaveBeenCalledTimes(1);
});

test('Escape closes a screen that is only watched', () => {
    const change = mock();
    const dialog = ControlDialog({
        open: true,
        onChange: change,
        closesOnEscape: true,
        children: null,
    });

    (dialog.props as { onOpenChange: (open: boolean, why: object) => void }).onOpenChange(false, {
        reason: 'escape-key',
    });
    expect(change.mock.calls).toEqual([[false]]);
});
