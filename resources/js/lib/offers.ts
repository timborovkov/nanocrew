import type { Service, ToolUse } from '@/lib/types';

/** An app a nano offered to connect, in the words of our own list. */
export interface Offer {
    app: string;
    name: string;
    /** Where it leads, which is where a sign-in or key would go. None if it goes through Composio. */
    address?: string;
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

    if (through === 'composio') {
        return { app, name };
    }

    return typeof address === 'string' ? { app, name, address } : undefined;
}

/** The connection someone made to it since. */
export function connectionTo({ app }: Offer, services: Service[]): Service | undefined {
    return services.find((service) => service.app === app);
}

/** Opens the form for the app, with nothing sent before its owner says so. */
export function connectAddress({ app, address }: Offer, nanoId: number): string {
    const way = address === undefined ? 'composio' : 'add';

    return `/settings/connections?${new URLSearchParams({ [way]: app, nano: String(nanoId) })}`;
}
