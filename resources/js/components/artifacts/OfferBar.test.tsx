import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';

import OfferBar from '@/components/artifacts/OfferBar';

test('shows all that would go, also what hides in it, and sends nothing as it appears', () => {
    let sent = 0;
    const drawn = renderToStaticMarkup(
        <OfferBar
            text={'Plan my week\n\n<b>Tea</b>\u202E on Monday'}
            nanoName="Rosa"
            onSend={() => {
                sent += 1;

                return Promise.resolve(undefined);
            }}
            onDismiss={() => undefined}
        />,
    );

    expect(drawn).toContain('Send this to Rosa?');
    expect(drawn).toContain('Plan my week\n\n&lt;b&gt;Tea&lt;/b&gt;⟨U+202E⟩ on Monday');
    // Someone who was pressing something in the artifact mustn't hit it...
    expect(drawn).toMatch(/<button[^>]* disabled=""[^>]*>[^<]*Send<\/button>/);
    expect(sent).toBe(0);
});
