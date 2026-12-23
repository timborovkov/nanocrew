import { Link } from '@inertiajs/react';

import ChatCard from '@/components/chat/ChatCard';
import { Button } from '@/components/ui/button';
import type { Service } from '@/lib/types';

/** Leads to where a server's owner can sign in again. */
export default function SignInCard({ service: { id, name } }: { service: Service }) {
    return (
        <ChatCard
            id={`sign-in-${id}`}
            label={`Sign in to ${name}`}
            title={`${name} needs you to sign in again.`}
            actions={
                <Button nativeButton={false} render={<Link href={`/settings/connections/${id}`} />}>
                    Sign in
                </Button>
            }
        />
    );
}
