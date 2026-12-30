import { expect, test } from 'bun:test';

import { renderToStaticMarkup } from 'react-dom/server';

import OpenTerminal from '@/components/computer/OpenTerminal';
import TerminalKeys, { PasteForm } from '@/components/computer/TerminalKeys';
import type { OpenTerminal as Opened } from '@/lib/terminal';

const terminal: Opened = {
    focus: () => undefined,
    paste: () => undefined,
    press: () => undefined,
    holdControl: () => undefined,
    text: () => '',
    announce: () => undefined,
};

const keys = ({ away = false, ended = false, control = false } = {}) =>
    renderToStaticMarkup(
        <TerminalKeys
            terminal={terminal}
            away={away}
            ended={ended}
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
    expect(keys()).toContain('Esc</button>');

    for (const locked of [keys({ away: true }), keys({ ended: true })]) {
        expect(locked).not.toContain('Esc</button>');
        expect(locked).toContain('aria-label="Copy what’s in sight"');
    }
});

test('it shows when the next key goes together with Ctrl', () => {
    expect(keys()).toContain('aria-pressed="false"');
    expect(keys({ control: true })).toContain('aria-pressed="true"');
});

test('what is in the paste field waits there until the connection is back', () => {
    const form = (away: boolean) =>
        renderToStaticMarkup(<PasteForm away={away} onPaste={() => undefined} />);

    expect(form(false)).not.toContain('disabled=""');
    expect(form(true)).toMatch(/<textarea(?![^>]*disabled="")[^>]*>/);
    expect(form(true)).toMatch(/<button[^>]*disabled=""/);
});
