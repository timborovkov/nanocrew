import { Link } from '@inertiajs/react';

/** Where to change who listens or speaks, for whoever just read who that is. */
export default function OtherModels() {
    return (
        <p className="text-body-sm text-muted-foreground">
            You can pick another model in{' '}
            <Link href="/settings/voice" className="text-link hover:underline">
                Settings, under Models &gt; Voice
            </Link>
            .
        </p>
    );
}
