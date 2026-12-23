import type { Server, ServerSignIn } from '@/lib/types';

/** What the form starts with. */
export interface Preset {
    id: string;
    name: string;
    address: string;
    signIn: ServerSignIn;
    /** The address where the server only offers tools that read. */
    readOnly?: string;
    tokenPage?: string;
}

const CUSTOM: Preset = { id: 'custom', name: '', address: '', signIn: 'none' };

export const PRESETS: Preset[] = [
    {
        id: 'github',
        name: 'GitHub',
        address: 'https://api.githubcopilot.com/mcp/',
        readOnly: 'https://api.githubcopilot.com/mcp/readonly',
        signIn: 'token',
        tokenPage: 'github.com/settings/personal-access-tokens',
    },
    { id: 'linear', name: 'Linear', address: 'https://mcp.linear.app/mcp', signIn: 'oauth' },
    { id: 'notion', name: 'Notion', address: 'https://mcp.notion.com/mcp', signIn: 'oauth' },
    CUSTOM,
];

const SIGN_INS: Record<ServerSignIn, string> = {
    none: 'No sign-in',
    token: 'Token',
    header: 'Header',
    oauth: 'Sign in with your account',
};

export const SIGN_IN_OPTIONS = (Object.keys(SIGN_INS) as ServerSignIn[]).map((value) => ({
    value,
    label: SIGN_INS[value],
}));

/** Who may use a server. */
export type Access = Pick<Server, 'all_nanos' | 'nano_ids'>;

/**
 * The nanos a new connection starts out for: what someone picked before a sign-in failed, or else
 * the nano whose page they came from, or else all of them.
 */
export function firstChoice(crew: { id: number }[], url: string, picked: unknown): Access {
    const cameFrom = Number(new URLSearchParams(url.split('?')[1]).get('nano'));
    const known = (ids: unknown[]) => {
        const wanted = new Set(ids);

        return crew.flatMap(({ id }) => (wanted.has(id) ? [id] : []));
    };

    if (Array.isArray(picked)) {
        return { all_nanos: false, nano_ids: known(picked) };
    }

    const nano_ids = known([cameFrom]);

    return { all_nanos: nano_ids.length === 0, nano_ids };
}

export function toolCount(count: number): string {
    return count === 1 ? '1 tool' : `${count} tools`;
}
