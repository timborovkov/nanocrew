import type { Service, ToolUse } from '@/lib/types';

/** An app a nano offered to connect, in the words of our own list. */
export interface Offer {
    app: string;
    name: string;
    /** Its own address, where a sign-in or key would go. None for an app that only Composio may have. */
    address?: string;
    /** Whether the card leads to Composio first. */
    managed: boolean;
}

/** The app that a call put on a card, if it did. One that was connected already gets none. */
export function offeredApp(use: ToolUse): Offer | undefined {
    const value = use.output?.value;

    if (
        use.tool !== 'offer_app' ||
        use.failed ||
        use.denied ||
        !value ||
        typeof value !== 'object'
    ) {
        return undefined;
    }

    const { app, name, address, through } = value as Record<string, unknown>;

    if (typeof app !== 'string' || typeof name !== 'string') {
        return undefined;
    }

    const managed = through === 'composio';

    if (typeof address === 'string') {
        return { app, name, address, managed };
    }

    return managed ? { app, name, managed } : undefined;
}

/** The connection someone made to it since. */
export function connectionTo({ app }: Offer, services: Service[]): Service | undefined {
    return services.find((service) => service.app === app);
}

/** Opens the form for the app, with nothing sent before its owner says so. */
export function connectAddress(app: string, way: 'add' | 'composio', nanoId: number): string {
    return `/settings/connections?${new URLSearchParams({ [way]: app, nano: String(nanoId) })}`;
}
