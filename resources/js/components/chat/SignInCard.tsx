import { Link } from '@inertiajs/react';

import ChatCard from '@/components/chat/ChatCard';
import AppLogo from '@/components/connections/AppLogo';
import { Button } from '@/components/ui/button';
import type { Service } from '@/lib/types';

/** Leads to where a server's owner can sign in again. */
export default function SignInCard({ service: { id, name, app } }: { service: Service }) {
    return (
        <ChatCard
            id={`sign-in-${id}`}
            label={`Sign in to ${name}`}
            title={`${name} needs you to sign in again.`}
            logo={<AppLogo app={app} name={name} />}
            actions={
                <Button nativeButton={false} render={<Link href={`/settings/connections/${id}`} />}>
                    Sign in
                </Button>
            }
        />
    );
}
