import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowLeftIcon } from 'lucide-react';
import { useState } from 'react';

import ApiForm from '@/components/connections/ApiForm';
import ApiSource from '@/components/connections/ApiSource';
import { buttonVariants } from '@/components/ui/button-variants';
import type { ApiPreview, Source } from '@/lib/apis';
import { firstChoice } from '@/lib/connections';
import type { Pickable, SharedProps } from '@/lib/types';

export default function NewApi() {
    const { props, url } = usePage<SharedProps & { nanos: Pickable[] }>();
    const access = firstChoice(props.nanos, url, null);
    const [read, setRead] = useState<{ source: Source; preview: ApiPreview } | null>(null);

    return (
        <section aria-labelledby="new-api" className="space-y-4">
            <Head title="Add an API" />
            <Link
                href="/settings/connections"
                className={buttonVariants({ variant: 'ghost', size: 'sm', className: '-ml-2.5' })}
            >
                <ArrowLeftIcon /> Connections
            </Link>
            <h2 id="new-api" className="text-heading3 font-medium">
                Add an API
            </h2>
            <p className="text-body text-muted-foreground">
                Your nanos can use any API that comes with an OpenAPI description. Nothing is added
                until you’ve seen what it offers.
            </p>
            {read ? (
                <ApiForm {...read} access={access} onBack={() => setRead(null)} />
            ) : (
                <ApiSource onRead={(source, preview) => setRead({ source, preview })} />
            )}
        </section>
    );
}
