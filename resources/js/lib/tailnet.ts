import type { Tailnet } from '@/lib/types';

/** How a nano’s computer does in its owner’s network, in a line. */
export function aboutTailnet(tailnet: Tailnet, nano: string): string {
    switch (tailnet.state) {
        case 'off':
            return `Lets ${nano} get to your own machines and servers.`;
        case 'asleep':
            return 'Connects again when the computer is on.';
        case 'connecting':
            return 'Connecting. If it stays like this, stop the computer and start it again.';
        case 'on':
            return tailnet.name ? `Connected as ${tailnet.name}.` : 'Connected.';
        case 'lost':
            return 'Tailscale doesn’t let it in any more. Connect it again with a new key.';
    }
}
