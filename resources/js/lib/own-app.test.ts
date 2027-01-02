import { afterEach, beforeEach, expect, test } from 'bun:test';

import { isArtifactWindow, openedAs, wear } from '@/lib/own-app';

const NAMES = ['window', 'document', 'matchMedia', 'navigator', 'sessionStorage'] as const;
const before = NAMES.map((name) => Object.getOwnPropertyDescriptor(globalThis, name));

const set = (name: string, value: unknown) =>
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });

/** A browser at this address, in a window of an app or a tab. */
function browse(search: string, isApp: boolean) {
    set('window', { location: { search } });
    set('matchMedia', () => ({ matches: isApp }));
}

interface Tag {
    attributes: Record<string, string>;
}

/** What's in the head, and only as much of one as `wear` needs. */
let head: Tag[];

function element(tag: string) {
    const attributes: Record<string, string> = { tag };

    return {
        attributes,
        setAttribute: (name: string, value: string) => void (attributes[name] = value),
        getAttribute: (name: string) => attributes[name] ?? null,
        remove() {
            head = head.filter((other) => other.attributes !== attributes);
        },
    };
}

beforeEach(() => {
    const saved = new Map<string, string>();

    head = [];
    set('navigator', {});
    set('sessionStorage', {
        getItem: (key: string) => saved.get(key) ?? null,
        setItem: (key: string, value: string) => saved.set(key, value),
        removeItem: (key: string) => saved.delete(key),
    });
    set('document', {
        createElement: element,
        head: {
            append: (tag: Tag) => head.push(tag),
            querySelector: (selector: string) => {
                const [, tag, name = '', value] = /^(\w+)\[(\w+)=(.+)\]$/.exec(selector) ?? [];

                return head.find(
                    ({ attributes }) => attributes.tag === tag && attributes[name] === value,
                );
            },
        },
    });
});

afterEach(() => {
    NAMES.forEach((name, index) => {
        const was = before[index];

        if (was) {
            Object.defineProperty(globalThis, name, was);
        } else {
            Reflect.deleteProperty(globalThis, name);
        }
    });
});

test('a window that the artifact’s app opened stays its own', () => {
    browse('?own', true);
    expect(openedAs('/pages/5')).toBe(true);

    // The address loses it with the first save...
    browse('', true);
    expect(openedAs('/pages/5')).toBe(true);
    expect(openedAs('/pages/50')).toBe(false);
    expect(isArtifactWindow()).toBe(true);
});

test('neither a tab nor Nanocrew’s own window is one', () => {
    browse('?own', false);
    expect(openedAs('/pages/5')).toBe(false);
    expect(isArtifactWindow()).toBe(false);

    browse('', true);
    expect(openedAs('/pages/5')).toBe(false);
    expect(isArtifactWindow()).toBe(false);
});

test('the page says which app it is, once, and nothing where it is none', () => {
    const said = () =>
        head.map(({ attributes }) => attributes.href ?? attributes.content).toSorted();

    wear({ manifest: '/pages/5/manifest', icon: '/app-icons/1/t/180', name: 'Trip' });
    wear({ manifest: '/pages/5/manifest', icon: '/app-icons/1/b/180', name: 'Budget' });
    expect(said()).toEqual(['/app-icons/1/b/180', '/pages/5/manifest', 'Budget']);

    wear();
    expect(head).toEqual([]);
});
