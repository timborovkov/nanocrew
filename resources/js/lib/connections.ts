import type { ServerSignIn } from '@/lib/types';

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

export const SIGN_INS: Record<ServerSignIn, string> = {
    none: 'No sign-in',
    token: 'Token',
    header: 'Header',
    oauth: 'Sign in with your account',
};

export function toolCount(count: number): string {
    return count === 1 ? '1 tool' : `${count} tools`;
}
