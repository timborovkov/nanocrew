import { Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import type { Service } from '@/lib/types';

/** Leads to where a server's owner can sign in again. */
export default function SignInCard({ service: { id, name } }: { service: Service }) {
    return (
        <section
            aria-label={`Sign in to ${name}`}
            className="flex max-w-[39rem] flex-wrap items-center gap-3 rounded-2xl bg-muted px-4 py-3"
        >
            <p className="flex-1 text-body font-medium">{name} needs you to sign in again.</p>
            <Button nativeButton={false} render={<Link href={`/settings/connections/${id}`} />}>
                Sign in
            </Button>
        </section>
    );
}
