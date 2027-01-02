import { useEffect, useState } from 'react';

import { forgetOffer, isInstalled } from '@/lib/install';
import { keep, kept } from '@/lib/kept';
import { isForOutsiders } from '@/lib/outsiders';

/** What an artifact is called on a home screen, and its icon there without the size. */
export interface AppCard {
    name: string;
    icon: string;
}

/** What the head of a page says about the app it's a part of. `app.html` has the same. */
interface Tags {
    manifest: string;
    icon: string;
    name: string;
}

const OURS: Tags = {
    manifest: '/manifest.webmanifest',
    icon: '/icons/apple-touch.png',
    name: 'Nanocrew',
};

function put(selector: string, make: () => HTMLElement, name: string, value?: string): boolean {
    const found = document.head.querySelector(selector);

    if (value === undefined) {
        found?.remove();

        return found !== null;
    }

    if (found?.getAttribute(name) === value) {
        return false;
    }

    // Some browsers only look at a new one...
    const tag = make();
    tag.setAttribute(name, value);
    found?.remove();
    document.head.append(tag);

    return true;
}

function make(tag: 'link' | 'meta', attributes: Record<string, string>): () => HTMLElement {
    return () => {
        const element = document.createElement(tag);

        Object.entries(attributes).forEach(([name, value]) => element.setAttribute(name, value));

        return element;
    };
}

/** Say which app the page is. Without tags, it's none. */
export function wear(tags?: Tags): void {
    const isOther = put(
        'link[rel=manifest]',
        make('link', { rel: 'manifest', crossorigin: 'use-credentials' }),
        'href',
        tags?.manifest,
    );

    put(
        'link[rel=apple-touch-icon]',
        make('link', { rel: 'apple-touch-icon' }),
        'href',
        tags?.icon,
    );
    put(
        'meta[name=apple-mobile-web-app-title]',
        make('meta', { name: 'apple-mobile-web-app-title' }),
        'content',
        tags?.name,
    );

    if (isOther) {
        forgetOffer();
    }
}

/**
 * While an artifact is open on its own, the browser finds its name and icon here instead of Nanocrew's. `base` is
 * the address that all of it is under.
 */
export function useOwnApp(base: string, { name, icon }: AppCard): void {
    useEffect(
        () => wear({ manifest: `${base}/manifest`, icon: `${icon}/180`, name }),
        [base, icon, name],
    );

    useEffect(() => () => wear(isForOutsiders(window.location.pathname) ? undefined : OURS), []);
}

const OPENED = 'own-app';

/**
 * Whether this window is the artifact's own, and not one of Nanocrew or a tab. Its manifest opens it with `own` in
 * the address, which is gone once something was saved.
 */
export function useOwnWindow(base: string): boolean {
    const [isOwn] = useState(() => openedAs(base));

    return isOwn;
}

/** The same, and keep what the address says for the rest of the visit. */
export function openedAs(base: string): boolean {
    if (!isInstalled()) {
        return false;
    }

    if (new URLSearchParams(window.location.search).has('own')) {
        keep('sessionStorage', OPENED, base);
    }

    return kept('sessionStorage', OPENED) === base;
}

/** Whether this window is an artifact's own, wherever in it someone went. Then nothing for Nanocrew belongs in it. */
export function isArtifactWindow(): boolean {
    return isInstalled() && !!kept('sessionStorage', OPENED);
}
