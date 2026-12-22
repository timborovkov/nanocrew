import { expect, test } from 'bun:test';

import { reveal } from '@/lib/reveal';

test('spells out characters that hide something', () => {
    expect(reveal('ls\u202E; rm\r')).toBe('ls⟨U+202E⟩; rm⟨U+000D⟩');
    expect(reveal('a\u200Bb\u200Dc\u2066d\u00ADe\uFEFFf\u001B[0m')).toBe(
        'a⟨U+200B⟩b⟨U+200D⟩c⟨U+2066⟩d⟨U+00AD⟩e⟨U+FEFF⟩f⟨U+001B⟩[0m',
    );
    expect(reveal('hi\u{E0068}\u{E0069}\u3164\u2800')).toBe('hi⟨U+E0068⟩⟨U+E0069⟩⟨U+3164⟩⟨U+2800⟩');
    expect(reveal('x\uFE0F\uFE01')).toBe('x⟨U+FE0F⟩⟨U+FE01⟩');
});

test('leaves everyday text and emoji alone', () => {
    const everyday = [
        'one\n\ttwo',
        'naïve café, 東京, Привет, שלום, 한국어',
        '👩‍👩‍👧‍👦 👍🏽 ❤️ 1️⃣ 🏳️‍🌈 🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿',
        // Persian and Hindi join or part letters with characters of their own...
        'می‌خواهم',
        'क्‍ष',
    ];

    for (const text of everyday) {
        expect(reveal(text)).toBe(text);
    }
});
