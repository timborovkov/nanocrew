import { expect, test } from 'bun:test';

import { renderToStaticMarkup } from 'react-dom/server';

import { SecretField } from '@/components/connections/SecretFields';

const field = { label: 'API key', hint: 'You can’t see it again.', value: '', onChange: () => {} };

test('one that’s saved says so, and can be left as it is', () => {
    const html = renderToStaticMarkup(<SecretField {...field} saved required={false} />);
    const [, id] = html.match(/<span id="([^"]+)"[^>]*>.*?Saved<\/span>/) ?? [];

    expect(id).toBeDefined();
    expect(html).toContain(`aria-describedby="${id} `);
    expect(html).toContain('placeholder="••');
    expect(html).toContain('To replace it, enter a new one.');
});

test('one that has to be entered again says it’s saved, and looks empty', () => {
    const html = renderToStaticMarkup(<SecretField {...field} saved />);

    expect(html).toContain('Saved');
    expect(html).not.toContain('••');
    expect(html).toContain(field.hint);
});

test('without one, nothing says it’s saved', () => {
    const html = renderToStaticMarkup(<SecretField {...field} />);

    expect(html).not.toContain('Saved');
    expect(html).not.toContain('••');
    expect(html).toContain(field.hint);
});
