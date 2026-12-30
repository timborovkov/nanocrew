import { expect, test } from 'bun:test';

import { renderToStaticMarkup } from 'react-dom/server';

import OpenTerminal from '@/components/computer/OpenTerminal';
import TerminalKeys from '@/components/computer/TerminalKeys';
import type { OpenTerminal as Opened } from '@/lib/terminal';

const terminal: Opened = {
    focus: () => undefined,
    paste: () => undefined,
    press: () => undefined,
    holdControl: () => undefined,
    text: () => '',
    announce: () => undefined,
};

const keys = (locked: boolean, control = false) =>
    renderToStaticMarkup(
        <TerminalKeys
            terminal={terminal}
            locked={locked}
            control={control}
            onControl={() => undefined}
        />,
    );

test('nothing connects before someone opens it', () => {
    const page = renderToStaticMarkup(
        <OpenTerminal
            path="/settings/coding/terminal"
            title="Your terminal"
            about="Never type a password."
            starting="Connecting."
        />,
    );

    expect(page).toContain('Terminal</button>');
    expect(page).not.toContain('Connecting');
});

test('what a terminal said can still be copied while nothing can be typed', () => {
    expect(keys(false)).toContain('Esc</button>');
    expect(keys(true)).not.toContain('Esc</button>');
    expect(keys(true)).toContain('aria-label="Copy what’s in sight"');
});

test('it shows when the next key goes together with Ctrl', () => {
    expect(keys(false)).toContain('aria-pressed="false"');
    expect(keys(false, true)).toContain('aria-pressed="true"');
});
