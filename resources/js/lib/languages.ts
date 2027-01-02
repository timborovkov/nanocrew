import type { LanguagePack } from '@/lib/types';

const SENTENCE = new Intl.ListFormat('en-GB', { type: 'conjunction' });

/** A language someone can add, and what comes with it. */
export interface Offer {
    name: string;
    pack: LanguagePack;
    others: string[];
}

/** People look for a language and not for a file, so each has a row of its own. */
export function languagesToAdd(packs: LanguagePack[], search: string): Offer[] {
    const wanted = plain(search);

    return packs
        .flatMap((pack) =>
            pack.is_added
                ? []
                : pack.languages
                      .filter((name) => goesBy(name, wanted))
                      .map((name) => offer(name, pack)),
        )
        .sort((one, other) => one.name.localeCompare(other.name, 'en'));
}

function offer(name: string, pack: LanguagePack): Offer {
    return { name, pack, others: pack.languages.filter((other) => other !== name) };
}

/** Added here as well, before the server says so. */
export function withAdded(packs: LanguagePack[], name: string): LanguagePack[] {
    return packs.map((pack) =>
        pack.name === name
            ? { ...pack, is_added: true, progress: { state: 'downloading', percent: 0 } }
            : pack,
    );
}

export function withoutRemoved(packs: LanguagePack[], name: string): LanguagePack[] {
    return packs.map((pack) =>
        pack.name === name ? { ...pack, is_added: false, progress: null } : pack,
    );
}

/** Names one after the other, as in a sentence. */
export function named(languages: string[]): string {
    return SENTENCE.format(languages);
}

function goesBy(name: string, wanted: string): boolean {
    return plain(name).includes(wanted);
}

function plain(text: string): string {
    return text.trim().toLowerCase();
}
