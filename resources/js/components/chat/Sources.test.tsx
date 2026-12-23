import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';

import Sources from '@/components/chat/Sources';

test('keeps a title in another direction from moving the site', () => {
    const drawn = renderToStaticMarkup(
        <Sources
            sources={[
                { title: 'שיבולת', address: 'https://a.test/\u202Ex', site: 'a.test', text: '' },
            ]}
        />,
    );

    expect(drawn).toContain('<bdi>שיבולת</bdi>');
    expect(drawn).toContain('<bdi>a.test</bdi>');
    expect(drawn).toContain('title="https://a.test/⟨U+202E⟩x"');
});
