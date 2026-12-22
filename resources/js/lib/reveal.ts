// Emoji, and scripts that join letters, need some invisible characters. Those are fine where they
// belong, and nowhere else.
const NORMAL = [
    String.raw`\p{RGI_Emoji}`,
    String.raw`\p{Emoji}[\uFE0E\uFE0F]\u20E3?`,
    String.raw`(?<=[\p{scx=Arab}\p{scx=Syrc}\p{scx=Mong}\p{scx=Deva}\p{scx=Bengali}\p{scx=Guru}\p{scx=Gujr}\p{scx=Orya}\p{scx=Taml}\p{scx=Telu}\p{scx=Knda}\p{scx=Mlym}\p{scx=Sinh}\p{scx=Mymr}\p{scx=Khmr}])[\u200C\u200D](?!\p{Cf})`,
    String.raw`(?<=\p{Script=Mongolian})[\u180B-\u180D\u180F](?!\p{Default_Ignorable_Code_Point})`,
    String.raw`(?<=\p{Script=Han})[\u{E0100}-\u{E01EF}](?!\p{Default_Ignorable_Code_Point})`,
].join('|');

// Number signs and the like, which count as format characters but can be seen.
const VISIBLE = String.raw`\u0600-\u0605\u06DD\u070F\u0890\u0891\u08E2\u{110BD}\u{110CD}`;

// Control characters except tabs and new lines, line separators, and everything that's meant to
// have no shape of its own. The last one is a blank that isn't a space.
const HIDDEN = String.raw`[\p{Cc}--[\t\n]]|[[\p{Default_Ignorable_Code_Point}\p{Cf}]--[${VISIBLE}]]|[\u2028\u2029\u2800]`;

const PATTERN = new RegExp(`(?:${NORMAL})|(?<hidden>${HIDDEN})`, 'gv');

/** Spell out characters that can't be seen, or that change the order text appears in. */
export function reveal(text: string): string {
    return text.replace(PATTERN, (found: string, hidden: string | undefined) =>
        hidden === undefined ? found : `⟨U+${codePoint(hidden)}⟩`,
    );
}

function codePoint(character: string): string {
    return (character.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0');
}
